//! The runner of `ferrijs-test-runner` on a browser host, with what only ferridriver has around it:
//! watch mode, the UI, and the fixtures that a Rust binary registers.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use rustc_hash::FxHashMap;

pub use ferrijs_test_runner::runner::{
  ExecuteSummary, PlanNarrower, ProjectHooks, ProjectPlans, ProjectRun, ProjectStream, RunBus, RunStop,
};

use crate::browser_host::BrowserHost;
use crate::config::{CliOverrides, IgnoredTests, ListFormat, RunConfig, TestConfig};
use crate::exit;
use crate::fixture::ArcValue;
use crate::model::{TestHooks, TestPlan};

#[cfg(all(feature = "watch-ui", feature = "ui-server"))]
mod watch_ui;
#[cfg(all(feature = "watch-ui", feature = "ui-server"))]
pub use watch_ui::{PlanBuild, WatchPlanFactory};

#[cfg(not(all(feature = "watch-ui", feature = "ui-server")))]
mod watch_ui_stub {
  use super::TestRunner;
  use crate::exit;
  use crate::model::TestPlan;

  /// What a cycle's factory produced: the plan, and what went wrong
  /// building it.
  #[derive(Default)]
  pub struct PlanBuild {
    pub plan: TestPlan,
    pub errors: Vec<String>,
  }

  impl PlanBuild {
    /// A build that went fine.
    #[must_use]
    pub fn ok(plan: TestPlan) -> Self {
      Self {
        plan,
        errors: Vec::new(),
      }
    }

    /// A build that produced nothing but the reason it produced nothing.
    #[must_use]
    pub fn failed(plan: TestPlan, error: impl Into<String>) -> Self {
      Self {
        plan,
        errors: vec![error.into()],
      }
    }
  }

  /// Async closure producing a fresh [`PlanBuild`] for a watch cycle.
  pub type WatchPlanFactory =
    Box<dyn Fn(Option<Vec<std::path::PathBuf>>) -> futures::future::BoxFuture<'static, PlanBuild> + Send + Sync>;

  impl TestRunner {
    /// Run in watch mode (requires the `watch-ui` and `ui-server` / `full` features).
    #[expect(
      clippy::unused_async,
      clippy::unused_async_trait_impl,
      clippy::needless_pass_by_ref_mut,
      reason = "matches the signature of `watch_ui::TestRunner::run_watch`"
    )]
    pub async fn run_watch(&mut self, _plan_factory: WatchPlanFactory, _watch_root: std::path::PathBuf) -> i32 {
      eprintln!("Error: --watch mode requires the `full` (watch-ui + ui-server) feature on `ferridriver-test`.");
      exit::USAGE
    }

    /// Run in UI mode (requires the `watch-ui` and `ui-server` / `full` features).
    #[expect(
      clippy::unused_async,
      clippy::unused_async_trait_impl,
      clippy::needless_pass_by_ref_mut,
      reason = "matches the signature of `watch_ui::TestRunner::run_ui`"
    )]
    pub async fn run_ui(
      &mut self,
      _plan_factory: WatchPlanFactory,
      _watch_root: std::path::PathBuf,
      _port: Option<u16>,
    ) -> i32 {
      eprintln!("Error: --ui mode requires the `full` (watch-ui + ui-server) feature on `ferridriver-test`.");
      exit::USAGE
    }

    /// Serve the run through the test-server UI app (requires the `watch-ui` and `ui-server` / `full` features).
    #[expect(
      clippy::unused_async,
      clippy::unused_async_trait_impl,
      clippy::needless_pass_by_ref_mut,
      reason = "matches the signature of `watch_ui::TestRunner::run_test_server`"
    )]
    pub async fn run_test_server(
      &mut self,
      _plan_factory: WatchPlanFactory,
      _root: std::path::PathBuf,
      _host: Option<String>,
      _port: Option<u16>,
    ) -> i32 {
      eprintln!(
        "Error: --ui test server mode requires the `full` (watch-ui + ui-server) feature on `ferridriver-test`."
      );
      exit::USAGE
    }
  }
}

#[cfg(not(all(feature = "watch-ui", feature = "ui-server")))]
pub use watch_ui_stub::{PlanBuild, WatchPlanFactory};

/// Runs tests that drive browsers.
///
/// What it does not say itself is the shared runner's, which it derefs to.
pub struct TestRunner {
  runner: ferrijs_test_runner::runner::TestRunner,
  host: Arc<BrowserHost>,
  overrides: CliOverrides,
  list_format: ListFormat,
  hooks: TestHooks,
  /// The values that the run was given.
  given: FxHashMap<String, ArcValue>,
}

impl Deref for TestRunner {
  type Target = ferrijs_test_runner::runner::TestRunner;

  fn deref(&self) -> &Self::Target {
    &self.runner
  }
}

impl DerefMut for TestRunner {
  fn deref_mut(&mut self) -> &mut Self::Target {
    &mut self.runner
  }
}

impl TestRunner {
  #[must_use]
  pub fn new(config: TestConfig, overrides: CliOverrides) -> Self {
    Self::with_hooks(config, TestHooks::default(), overrides)
  }

  /// A runner with the suite's own global `hooks`.
  #[must_use]
  pub fn with_hooks(config: TestConfig, hooks: TestHooks, overrides: CliOverrides) -> Self {
    crate::product::install();
    Self::on(Arc::new(BrowserHost::new(config)), hooks, overrides)
  }

  /// A runner for one run of the same session, under another config. It shares the browser that
  /// the session keeps, where that is the one `config` asks for.
  pub(crate) fn beside(&self, config: TestConfig, overrides: CliOverrides) -> Self {
    Self::on(Arc::new(self.host.beside(config)), self.hooks.clone(), overrides).with_global_fixtures(self.given.clone())
  }

  fn on(host: Arc<BrowserHost>, hooks: TestHooks, overrides: CliOverrides) -> Self {
    // The reporters are made with the runner, and some of them ask for the browser.
    let run = host.settled();
    Self {
      runner: ferrijs_test_runner::runner::TestRunner::with_hooks(run, hooks.clone(), overrides.run.clone())
        .with_fixtures(crate::discovery::collect_rust_fixtures())
        .with_host(Arc::clone(&host) as Arc<dyn ferrijs_test_runner::host::TestHost>),
      host,
      list_format: if overrides.run.list_json {
        ListFormat::Json
      } else {
        ListFormat::Default
      },
      overrides,
      hooks,
      given: FxHashMap::default(),
    }
  }

  /// Have `hook` mend the selectors that find nothing.
  #[must_use]
  pub fn with_heal_hook(self, hook: Arc<dyn ferridriver::heal::HealHook>) -> Self {
    self.host.heal_with(hook);
    self
  }

  /// Give the run `values`, which tests and fixtures ask for by name.
  #[must_use]
  pub fn with_global_fixtures(mut self, values: FxHashMap<String, ArcValue>) -> Self {
    self.given.clone_from(&values);
    self.runner = self.runner.with_global_values(values);
    self
  }

  /// The host that its workers get their browsers from.
  #[must_use]
  pub fn host(&self) -> &Arc<BrowserHost> {
    &self.host
  }

  /// The config of the run.
  #[must_use]
  pub fn settings(&self) -> &Arc<TestConfig> {
    self.host.config()
  }

  /// The command line, with what only ferridriver takes.
  #[must_use]
  pub fn command_line(&self) -> &CliOverrides {
    &self.overrides
  }

  pub fn set_list_format(&mut self, format: ListFormat) {
    self.list_format = format;
  }

  /// Run the tests of `plan`, or list them where that was asked for. Answers the exit status.
  pub async fn run(&mut self, plan: TestPlan) -> i32 {
    match self.checked(&plan) {
      Some(code) => code,
      None => Box::pin(self.runner.run(plan)).await,
    }
  }

  /// [`Self::run`] for a command that runs once, which a signal ends.
  pub async fn run_with_signals(&mut self, plan: TestPlan) -> i32 {
    match self.checked(&plan) {
      Some(code) => code,
      None => Box::pin(self.runner.run_with_signals(plan)).await,
    }
  }

  /// The exit status of a plan that is not to run: its fixtures are not there, or it was only to
  /// be listed for `cargo nextest`.
  fn checked(&self, plan: &TestPlan) -> Option<i32> {
    if self.runner.overrides().list_only && self.list_format == ListFormat::Terse {
      return Some(self.print_terse_list(plan));
    }
    let checked = crate::discovery::check_fixture_names().and_then(|()| self.check_requested_fixtures(plan));
    let message = checked.err()?;
    eprintln!("Error: {message}");
    Some(exit::USAGE)
  }

  /// Refuse a selected `#[ferritest]` that takes a fixture there is none of, before anything runs.
  fn check_requested_fixtures(&self, plan: &TestPlan) -> Result<(), String> {
    let fixtures = crate::discovery::collect_rust_fixtures();
    let known = BROWSER_FIXTURES.iter().copied();
    let known = known.chain(fixtures.keys().map(String::as_str));
    let known = known.chain(self.given.keys().map(String::as_str)).collect();
    let mut lacking = crate::discovery::tests_without_fixture(&known).peekable();
    if lacking.peek().is_none() {
      return Ok(());
    }
    let selected = self.runner.list(plan)?;
    let is_selected = |test: &crate::discovery::TestRegistration| {
      selected.iter().any(|listed| {
        let id = &listed.id;
        id.file == test.file && id.name == test.name && id.line == usize::try_from(test.line).ok()
      })
    };
    match lacking.find(|(test, _)| is_selected(test)) {
      None => Ok(()),
      Some((test, unknown)) => Err(format!(
        "test '{}' ({}:{}) takes a fixture '{unknown}', and there is none of that name. There are: {}",
        test.name,
        test.file,
        test.line,
        known.iter().copied().collect::<Vec<_>>().join(", ")
      )),
    }
  }

  /// The listing of libtest, which `cargo nextest` reads.
  ///
  /// With `--ignored` a name is there only when a plain run would run nothing under it: nextest
  /// skips a name that is there altogether, and one name can stand for a test in several projects
  /// or for a serial suite.
  #[must_use]
  pub fn print_terse_list(&self, plan: &TestPlan) -> i32 {
    let every = RunConfig {
      ignored: IgnoredTests::Include,
      ..self.runner.config().clone()
    };
    let every = self
      .runner
      .with_run_options(Arc::new(every), self.runner.overrides().clone());
    let listed = self
      .runner
      .list(plan)
      .and_then(|listed| Ok((listed, every.list(plan)?)));
    let (listed, all) = match listed {
      Ok(listed) => listed,
      Err(message) => {
        eprintln!("Error: {message}");
        return exit::USAGE;
      },
    };
    let names = crate::listing::terse_names(&listed, &all, std::env::var_os("NEXTEST").is_some());
    match crate::listing::print_terse(&names) {
      Ok(()) => exit::PASSED,
      Err(error) => {
        eprintln!("Error: could not write the listing: {error}");
        exit::INFRASTRUCTURE
      },
    }
  }
}

/// What a test can take besides the fixtures of its suite.
const BROWSER_FIXTURES: &[&str] = &["browser", "context", "page", "request", "test_info"];
