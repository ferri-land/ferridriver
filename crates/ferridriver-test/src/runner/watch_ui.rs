//! Watch mode (TUI / headless), UI server, and test-server orchestration.

use super::{PlanBuild, TestRunner, WatchPlanFactory};
use crate::config::{CliOverrides, TestConfig};
use crate::exit;
use crate::model::TestPlan;
use crate::reporter::{EventBusBuilder, ReporterDriver, ReporterSet};

impl TestRunner {
  /// Run in watch mode: re-run tests on file changes with interactive keyboard controls.
  ///
  /// Launches a browser once and reuses it across all runs. Watches the project
  /// directory for file changes and dispatches re-runs based on change type.
  ///
  /// # Arguments
  ///
  /// * `plan_factory` — Closure that generates a `TestPlan`. Receives an optional slice
  ///   of changed file paths — when `Some`, the factory should only re-process those files
  ///   (e.g., re-parse only changed `.feature` files). When `None`, generate the full plan.
  /// * `watch_root` — Root directory to watch for file changes.
  pub async fn run_watch(&mut self, plan_factory: WatchPlanFactory, watch_root: std::path::PathBuf) -> i32 {
    use crate::watch::FileWatcher;

    // Launch browser once — reuse across all watch cycles.
    if !self.open_session().await {
      return exit::INFRASTRUCTURE;
    }

    // Start file watcher — uses test_match globs for classification, test_ignore for filtering.
    let watcher = match FileWatcher::new(
      &watch_root,
      &self.settings().run.test_match,
      &self.settings().run.test_ignore,
    ) {
      Ok(w) => w,
      Err(e) => {
        eprintln!("Failed to start file watcher: {e}");
        return 1;
      },
    };

    // Try TUI (requires TTY). Falls back to non-interactive for CI/pipes.
    let tui_result = crate::tui::WatchTui::new();

    match tui_result {
      Ok((mut tui, tui_tx)) => {
        Box::pin(self.run_watch_tui(&mut tui, tui_tx, &watcher, &plan_factory)).await;
        tui.shutdown();
      },
      Err(e) => {
        // Non-TTY fallback: file changes only, no keyboard, normal terminal output.
        tracing::debug!(target: "ferridriver::watch", "TUI unavailable ({e}), running non-interactive");
        Box::pin(self.run_watch_headless(&watcher, &plan_factory)).await;
      },
    }

    // Cleanup.
    self.close_session().await
  }

  /// Launch the browser that the runs of this session share. Says why it could not.
  async fn open_session(&self) -> bool {
    let opened = Box::pin(self.host.open_session()).await;
    opened.inspect_err(|error| eprintln!("Error: {error}")).is_ok()
  }

  async fn close_session(&self) -> i32 {
    match self.host.close_session().await {
      Ok(()) => exit::PASSED,
      Err(error) => {
        eprintln!("browser cleanup failed: {error}");
        exit::FAILED
      },
    }
  }

  /// Execute a plan while draining TUI messages in real-time.
  ///
  /// Creates a fresh `EventBus` + `ReporterDriver` per run cycle. The driver
  /// runs in a spawned task; `execute()` and `tui.drain_while_running()` run
  /// concurrently via `tokio::join!`, so the TUI renders events as they arrive.
  /// Execute a plan while draining TUI messages in real-time.
  /// Returns true if the user cancelled (q/Ctrl+C during run).
  async fn run_with_tui_drain(
    &self,
    plan: TestPlan,
    tui: &mut crate::tui::WatchTui,
    reporters: &mut ReporterSet,
  ) -> bool {
    let mut builder = EventBusBuilder::new();
    let reporter_sub = builder.subscribe();
    let bus = builder.build();

    let driver = ReporterDriver::new(std::mem::take(reporters), reporter_sub);
    let driver_handle = tokio::spawn(driver.run());

    // Execute tests and drain TUI concurrently via select!.
    // If the user presses q/Ctrl+C, drain returns Cancelled and
    // select! drops the execute future (cancelling it).
    let cancelled = tokio::select! {
      _ = self.execute(plan, bus.clone()) => {
        tui.flush();
        false
      }
      result = tui.drain_while_running() => {
        matches!(result, crate::tui::DrainResult::Cancelled)
      }
    };

    bus.close();
    if let Ok(done) = driver_handle.await {
      *reporters = done;
    }

    cancelled
  }

  /// TUI watch loop: ratatui inline viewport with status bar + key controls.
  async fn run_watch_tui(
    &self,
    tui: &mut crate::tui::WatchTui,
    tui_tx: tokio::sync::mpsc::UnboundedSender<crate::tui::TuiMessage>,
    watcher: &crate::watch::FileWatcher,
    plan_factory: &WatchPlanFactory,
  ) {
    use crate::interactive::WatchCommand;

    let mut grep_filter: Option<String> = None;

    // In place of the ones that write to the terminal, which is the TUI's now.
    let mut reporters = ReporterSet::default();
    reporters.replace(vec![
      Box::new(crate::tui_reporter::TuiReporter::new(
        tui_tx.clone(),
        self.settings().has_bdd,
      )),
      Box::new(crate::reporter::rerun::RerunReporter::new(
        self.settings().run.output_dir.join("@rerun.txt"),
      )),
    ]);

    // Initial run — TUI drains messages in real-time.
    let plan = plan_or_report(plan_factory(None).await);
    if self.run_with_tui_drain(plan, tui, &mut reporters).await {
      return; // User cancelled during initial run.
    }
    tui.set_status(crate::tui::WatchStatus::Idle);

    // Watch loop — TUI handles both key input and message display.
    loop {
      tokio::select! {
        change = watcher.recv() => {
          let Some(change) = change else { break };
          let mut all_changes = vec![change];
          all_changes.extend(watcher.drain_deduped());

          let (run_all, changed_paths) = classify_changes(&all_changes);
          if !run_all && changed_paths.is_empty() { continue; }

          let mut plan = build_plan_for_changes(plan_factory, run_all, &changed_paths).await;
          // Apply active filter to file-change re-runs.
          if let Some(ref pattern) = grep_filter {
            crate::discovery::filter_by_grep(&mut plan, pattern, false);
          }
          if plan.total_tests == 0 { continue; }

          if self.run_with_tui_drain(plan, tui, &mut reporters).await { break; }
          tui.set_status(crate::tui::WatchStatus::Idle);
        }

        cmd = tui.next_command() => {
          let Some(cmd) = cmd else { break };
          match cmd {
            WatchCommand::Quit => break,
            WatchCommand::RunAll => {
              grep_filter = None;
              tui.set_active_filter(None);
              if self.run_with_tui_drain(plan_or_report(plan_factory(None).await), tui, &mut reporters).await { break; }
              tui.set_status(crate::tui::WatchStatus::Idle);
            }
            WatchCommand::RunFailed => {
              let mut plan = plan_or_report(plan_factory(None).await);
              let rerun_path = self.settings().run.output_dir.join("@rerun.txt");
              if rerun_path.exists() {
                crate::discovery::filter_by_rerun(&mut plan, &rerun_path);
              }
              // Apply active filter on top of failed filter.
              if let Some(ref pattern) = grep_filter {
                crate::discovery::filter_by_grep(&mut plan, pattern, false);
              }
              if plan.total_tests > 0
                && self.run_with_tui_drain(plan, tui, &mut reporters).await { break; }
              tui.set_status(crate::tui::WatchStatus::Idle);
            }
            WatchCommand::Rerun => {
              let mut plan = plan_or_report(plan_factory(None).await);
              if let Some(ref pattern) = grep_filter {
                crate::discovery::filter_by_grep(&mut plan, pattern, false);
              }
              if self.run_with_tui_drain(plan, tui, &mut reporters).await { break; }
              tui.set_status(crate::tui::WatchStatus::Idle);
            }
            WatchCommand::RunTest(selector) => {
              let mut plan = plan_or_report(plan_factory(None).await);
              filter_plan_by_test_id(&mut plan, &selector);
              if plan.total_tests > 0
                && self.run_with_tui_drain(plan, tui, &mut reporters).await { break; }
              tui.set_status(crate::tui::WatchStatus::Idle);
            }
            WatchCommand::FilterByName(pattern) => {
              if !pattern.is_empty() {
                grep_filter = Some(pattern.clone());
                let mut plan = plan_or_report(plan_factory(None).await);
                crate::discovery::filter_by_grep(&mut plan, &pattern, false);
                if self.run_with_tui_drain(plan, tui, &mut reporters).await { break; }
              }
              tui.set_status(crate::tui::WatchStatus::Idle);
            }
          }
        }
      }
    }
  }

  /// Non-interactive watch: file changes only, no keyboard, normal terminal output.
  async fn run_watch_headless(&mut self, watcher: &crate::watch::FileWatcher, plan_factory: &WatchPlanFactory) {
    // Initial run.
    let plan = plan_or_report(plan_factory(None).await);
    let _ = Box::pin(self.run(plan)).await;
    eprintln!("\n\x1b[2mWatching for changes (non-interactive)...\x1b[0m\n");

    loop {
      let Some(change) = watcher.recv().await else { break };
      let mut all_changes = vec![change];
      all_changes.extend(watcher.drain_deduped());

      let (run_all, changed_paths) = classify_changes(&all_changes);
      if !run_all && changed_paths.is_empty() {
        continue;
      }

      eprintln!("\n\x1b[2mChange detected, re-running...\x1b[0m\n");

      let plan = build_plan_for_changes(plan_factory, run_all, &changed_paths).await;
      if plan.total_tests == 0 {
        eprintln!("No tests matched changed files.");
        continue;
      }

      let _ = Box::pin(self.run(plan)).await;
      eprintln!("\n\x1b[2mWatching for changes (non-interactive)...\x1b[0m\n");
    }
  }

  /// Serve UI mode until its window is closed.
  pub async fn serve_ui(&mut self, plan_factory: WatchPlanFactory, root: std::path::PathBuf, port: Option<u16>) -> i32 {
    use crate::test_server::{driver, web};

    // The UI shows each test's trace, including while it runs.
    self.host.follow_traces(true);
    ferridriver::trace::sweep_stale_spools();
    let output_dir = &self.settings().run.output_dir;
    crate::artifacts::sweep(output_dir);
    let output_dir = std::path::absolute(output_dir).unwrap_or_else(|_| output_dir.clone());
    let root = std::path::absolute(&root).unwrap_or(root);

    let web::UiSession { server, closed } = match web::open(&root, &output_dir, port).await {
      Ok(session) => session,
      Err(error) => {
        eprintln!("Error: UI mode: {error}");
        return exit::INFRASTRUCTURE;
      },
    };
    // One browser for every run the UI asks for: a launch per click is
    // most of the wait in a UI session.
    if !self.open_session().await {
      return exit::INFRASTRUCTURE;
    }
    let settings = &self.settings().run;
    let changes = match crate::watch::FileWatcher::new(&root, &settings.test_match, &settings.test_ignore) {
      Ok(watcher) => watcher.into_paths(),
      Err(error) => {
        eprintln!("changes of files go unnoticed: {error}");
        tokio::sync::mpsc::unbounded_channel().1
      },
    };

    let runner = std::mem::replace(self, TestRunner::new(TestConfig::default(), CliOverrides::default()));
    *self = Box::pin(driver::serve(runner, plan_factory, root, server, changes, closed)).await;

    self.close_session().await
  }
}

/// Classify file changes into run-all vs specific changed files.
fn classify_changes(changes: &[crate::watch::ChangeKind]) -> (bool, Vec<std::path::PathBuf>) {
  use crate::watch::ChangeKind;
  let mut run_all = false;
  let mut changed_paths = Vec::new();
  for change in changes {
    match change {
      ChangeKind::SourceFile(_) | ChangeKind::StepFile(_) | ChangeKind::Config => {
        run_all = true;
      },
      ChangeKind::TestFile(p) | ChangeKind::FeatureFile(p) => {
        changed_paths.push(p.clone());
      },
    }
  }
  (run_all, changed_paths)
}

/// Take a cycle's plan, printing whatever went wrong building it — a
/// terminal watch run has no other surface for a discovery failure.
fn plan_or_report(build: PlanBuild) -> TestPlan {
  for error in &build.errors {
    eprintln!("{error}");
  }
  build.plan
}

/// Build a test plan, optionally filtered to changed files.
async fn build_plan_for_changes(
  plan_factory: &WatchPlanFactory,
  run_all: bool,
  changed_paths: &[std::path::PathBuf],
) -> TestPlan {
  let changed = if run_all { None } else { Some(changed_paths.to_vec()) };
  let mut plan = plan_or_report(plan_factory(changed).await);

  // Filter plan to changed files if applicable.
  if !run_all {
    retain_tests_in_files(&mut plan, changed_paths);
  }

  plan
}

/// Narrow a plan to tests whose file matches one of the changed paths
/// (by file name). No-op when `changed_paths` is empty.
fn retain_tests_in_files(plan: &mut TestPlan, changed_paths: &[std::path::PathBuf]) {
  if changed_paths.is_empty() {
    return;
  }
  let changed_names: rustc_hash::FxHashSet<&str> = changed_paths
    .iter()
    .filter_map(|p| p.file_name().and_then(|n| n.to_str()))
    .collect();
  for suite in &mut plan.suites {
    suite
      .tests
      .retain(|t| changed_names.iter().any(|name| t.id.file.contains(name)));
  }
  plan.suites.retain(|s| !s.tests.is_empty());
  plan.total_tests = plan.suites.iter().map(|s| s.tests.len()).sum();
}

/// Narrow a plan to a single test matching `selector` by execution key,
/// full name, or exact display/test name.
fn filter_plan_by_test_id(plan: &mut TestPlan, selector: &str) {
  let has_exact_key = plan.suites.iter().any(|suite| {
    suite
      .tests
      .iter()
      .any(|test| test.id.execution_key() == selector || test.id.full_name() == selector)
  });

  if has_exact_key {
    for suite in &mut plan.suites {
      suite
        .tests
        .retain(|test| test.id.execution_key() == selector || test.id.full_name() == selector);
    }
    plan.suites.retain(|s| !s.tests.is_empty());
    plan.total_tests = plan.suites.iter().map(|s| s.tests.len()).sum();
  } else {
    let exact = format!("^{}$", regex::escape(selector));
    crate::discovery::filter_by_grep(plan, &exact, false);
  }
}
