//! What ferridriver adds to a test run: a browser for each worker, a context for each test,
//! recordings, web servers and mocks.
//!
//! When a test runs, for how long, and what a failure means is `ferrijs-test-runner`'s. It asks
//! the host here at the points where a browser has something to do.

mod artifacts;
mod attempt;
mod browser;
mod context_config;
mod context_pool;
mod resources;
mod run_servers;
mod trace_steps;
mod worker;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ferridriver::heal::HealHook;
use ferridriver::options::LaunchPlan;
use ferridriver::state::ConnectMode;
use ferridriver::{Browser, Feature};
use ferrijs_test_runner::config::HostValue;
use ferrijs_test_runner::host::{HostFuture, RunStart, TestHost, WorkerHost, WorkerStart};

use crate::config::{FilePattern, ProjectPart, RunConfig, TestConfig};
use crate::model::{TestCase, TestFailure};
use crate::snapshot::rebaseline::Rebaseline;
use crate::snapshot_path::SnapshotKind;

pub use browser::BrowserHandle;
pub(crate) use browser::{SharedBrowser, build_launch_plan};
use browser::{SharedBrowsers, same_launch};
pub use resources::ContextOptions;
use run_servers::RunServers;
use worker::BrowserWorker;

/// The `use` options that belong to a browser process, so that a test which sets one of them
/// needs a worker with a browser of its own.
pub(crate) const WORKER_OPTIONS: &[&str] = &[
  "backend",
  "browserName",
  "channel",
  "connectOptions",
  "defaultBrowserType",
  "headless",
  "instance",
  "launchOptions",
  "screenshot",
  "trace",
  "transport",
  "video",
];

/// ferridriver's settings of a config that the host has settled.
#[must_use]
pub fn settings(config: &RunConfig) -> Option<Arc<TestConfig>> {
  config.host.share()
}

/// `config` as a script sees it: Playwright's `FullConfig`, with each project as it was settled.
#[must_use]
pub fn describe(config: &TestConfig) -> serde_json::Value {
  use ferrijs_test_runner::reporter::api::{full_config, full_project};
  let host = BrowserHost::new(config.clone());
  let run = host.settled();
  let mut document = full_config(&run);
  let projects = run.projects.iter().map(|project| {
    let mut merged = run.merge_project(project);
    let mut document = full_project(&merged, Some(project));
    if host.configure(&mut merged).is_ok()
      && let Some(document) = document.as_object_mut()
    {
      host.describe_config(&merged, document);
    }
    document
  });
  let projects: Vec<_> = projects.collect();
  if let Some(document) = document.as_object_mut() {
    host.describe_config(&run, document);
    if !projects.is_empty() {
      document.insert("projects".into(), projects.clone().into());
      document.insert("filteredProjects".into(), projects.into());
    }
  }
  document
}

/// The host of a run whose tests drive browsers.
pub struct BrowserHost {
  /// The config of the run, as it was loaded.
  config: Arc<TestConfig>,
  /// The browser that a watch or UI session keeps between its runs.
  session: Arc<Mutex<Option<SharedBrowser>>>,
  shared: Arc<SharedBrowsers>,
  /// Raised when a browser did not start, to tell a run that could not go on from one whose
  /// tests failed.
  launch_failed: Arc<AtomicBool>,
  /// App servers to start with the run.
  apps: Arc<Mutex<Vec<crate::app::StartServer>>>,
  heal_hook: Mutex<Option<Arc<dyn HealHook>>>,
  up: tokio::sync::Mutex<Up>,
}

/// What a run holds up, in the order it came.
#[derive(Default)]
struct Up {
  rebaseline: Option<Rebaseline>,
  servers: Option<RunServers>,
  /// Those of the projects, by the project's name.
  of_projects: Vec<(String, crate::server::WebServerManager)>,
}

impl BrowserHost {
  #[must_use]
  pub fn new(config: TestConfig) -> Self {
    Self {
      config: Arc::new(config),
      session: Arc::default(),
      shared: Arc::default(),
      launch_failed: Arc::default(),
      apps: Arc::default(),
      heal_hook: Mutex::default(),
      up: tokio::sync::Mutex::default(),
    }
  }

  /// A host for a run of the same session under `config`.
  pub(crate) fn beside(&self, config: TestConfig) -> Self {
    Self {
      session: Arc::clone(&self.session),
      apps: Arc::clone(&self.apps),
      heal_hook: Mutex::new(held(&self.heal_hook).clone()),
      ..Self::new(config)
    }
  }

  /// The config of the run.
  #[must_use]
  pub fn config(&self) -> &Arc<TestConfig> {
    &self.config
  }

  /// The part of it that is the runner's, with the rest where its host's value goes.
  pub(crate) fn settled(&self) -> RunConfig {
    RunConfig {
      host: HostValue::new(TestConfig::clone(&self.config)),
      ..self.config.run.clone()
    }
  }

  /// Have `hook` mend the selectors that find nothing.
  pub(crate) fn heal_with(&self, hook: Arc<dyn HealHook>) {
    *held(&self.heal_hook) = Some(hook);
  }

  /// Start `servers` with the next run.
  pub(crate) fn serve(&self, servers: Vec<crate::app::StartServer>) {
    *held(&self.apps) = servers;
  }

  /// Launch the browser that the runs of a session share.
  ///
  /// # Errors
  ///
  /// Returns why it did not start.
  pub(crate) async fn open_session(&self) -> Result<Arc<Browser>, String> {
    let (plan, connection) = launch_of(&self.config)?;
    let browser = Browser::launch_with_plan(plan.clone(), connection.clone()).await;
    let browser = Arc::new(browser.map_err(|error| format!("Failed to launch browser: {error}"))?);
    *held(&self.session) = Some(SharedBrowser {
      browser: Arc::clone(&browser),
      plan,
      connection,
    });
    Ok(browser)
  }

  /// Close what [`Self::open_session`] launched.
  ///
  /// # Errors
  ///
  /// Returns why it did not close.
  pub(crate) async fn close_session(&self) -> ferridriver::Result<()> {
    let session = held(&self.session).take();
    match session {
      Some(session) => session.browser.close().await,
      None => Ok(()),
    }
  }

  /// A handle on the browser that `config` asks for: the session's, one that several workers
  /// share, or one of its own.
  fn browser_for(&self, worker: &WorkerStart, config: &TestConfig) -> Result<BrowserHandle, String> {
    let (plan, connection) = launch_of(config)?;
    let session = held(&self.session)
      .as_ref()
      .filter(|session| session.connection == connection && same_launch(&session.plan, &plan))
      .map(|session| Arc::clone(&session.browser));
    if let Some(browser) = session {
      return Ok(BrowserHandle::from_shared(browser));
    }
    let own = || {
      BrowserHandle::with_connection(plan.clone(), connection.clone())
        .reporting_launch_failure(Arc::clone(&self.launch_failed))
        .recycling_contexts(config.context_reuse)
    };
    let workers = config.run.worker_count();
    Ok(match browser::sharers(&plan, &connection, workers) {
      Some(count) => self.shared.borrow(worker, count, own),
      None => own(),
    })
  }

  async fn start(&self, run: RunStart<'_>) -> Result<(), TestFailure> {
    let config = settings(run.config).unwrap_or_else(|| Arc::clone(&self.config));
    ferridriver::actions::set_stable_check(match config.stable_check {
      crate::config::StableCheck::Playwright => ferridriver::actions::StableCheck::Playwright,
      crate::config::StableCheck::Frame => ferridriver::actions::StableCheck::Frame,
    });
    self.launch_failed.store(false, Ordering::SeqCst);
    let mut up = self.up.lock().await;
    up.rebaseline = Some(Rebaseline::begin(&config));
    if let Some(url) = &config.base_url {
      crate::config::publish_run_base_url(url);
    }
    let apps = std::mem::take(&mut *held(&self.apps));
    let servers = RunServers::start(&config.web_server, apps, run.events)
      .await
      .map_err(TestFailure::msg)?;
    if config.base_url.is_none()
      && let Some(url) = servers.base_url()
    {
      crate::config::publish_run_base_url(&url);
      tracing::info!(target: "ferridriver::runner", "served base_url={url}");
    }
    up.servers = Some(servers);
    Ok(())
  }

  async fn end(&self) -> Result<(), TestFailure> {
    let up = std::mem::take(&mut *self.up.lock().await);
    let closed = self.shared.close_all().await;
    let has_died = match up.servers {
      Some(servers) => servers.stop().await,
      None => false,
    };
    if let Some(rebaseline) = up.rebaseline {
      rebaseline.finish();
    }
    if self.launch_failed.load(Ordering::SeqCst) {
      return Err(TestFailure::msg("A browser did not start, so its tests did not run."));
    }
    if has_died {
      return Err(TestFailure::msg("An app server stopped while the tests ran."));
    }
    closed.map_err(|error| TestFailure::msg(format!("browser cleanup failed: {error}")))
  }

  async fn start_servers_of(&self, project: &RunConfig) -> Result<(), TestFailure> {
    let Some(project) = &project.project else { return Ok(()) };
    let (own, _) = ProjectPart::read(project).map_err(|error| TestFailure::msg(error.to_string()))?;
    if own.web_server.is_empty() {
      return Ok(());
    }
    let servers = crate::server::WebServerManager::start(&own.web_server)
      .await
      .map_err(|error| TestFailure::msg(format!("webServer start failed: {error}")))?;
    self.up.lock().await.of_projects.push((project.name.clone(), servers));
    Ok(())
  }

  async fn stop_servers_of(&self, project: &RunConfig) {
    let Some(project) = &project.project else { return };
    let servers = {
      let of_projects = &mut self.up.lock().await.of_projects;
      let at = of_projects.iter().position(|(name, _)| *name == project.name);
      at.map(|at| of_projects.swap_remove(at).1)
    };
    if let Some(servers) = servers {
      servers.stop().await;
    }
  }
}

/// Have `patterns`, which a project keeps its tests by, name the files with tests that only
/// ferridriver has: plain scripts, and features in a BDD run. No pattern at all keeps every file.
fn match_own_files(config: &TestConfig, patterns: &mut Vec<FilePattern>) {
  if patterns.is_empty() {
    return;
  }
  let scripts = config.script_match.iter().map(|pattern| pattern.as_str().into());
  let named = config.command_line.files.iter().map(|file| crate::files::only(file));
  // Cargo says which files those of `[test.rust]` are in.
  let has_own = config
    .run
    .project
    .as_ref()
    .is_some_and(|project| project.test_match.is_some());
  let of_cargo = (config.rust.is_some() && !has_own).then(|| "**/*.rs".into());
  let missing: Vec<FilePattern> = scripts
    .chain(named)
    .chain(of_cargo)
    .filter(|pattern| !patterns.contains(pattern))
    .collect();
  patterns.extend(missing);
}

/// The `use` options that `config` comes to, wherever they were written. What is not set is not
/// there, but for `viewport`, where null says that there is to be none.
fn used_options(config: &TestConfig) -> serde_json::Map<String, serde_json::Value> {
  let mut used = config.browser.use_options.written();
  if let Some(url) = &config.base_url {
    used.insert("baseURL".into(), url.clone().into());
  }
  used.insert("browserName".into(), config.browser.browser.clone().into());
  used.insert("headless".into(), config.browser.headless.into());
  used
}

/// How the browser of `config` is started or reached.
pub(crate) fn launch_of(config: &TestConfig) -> Result<(LaunchPlan, ConnectMode), String> {
  let plan = build_launch_plan(&config.browser)?;
  let connection = config.browser.resolve_instance().map_err(|error| error.to_string())?;
  Ok((plan, connection.unwrap_or(ConnectMode::Launch)))
}

/// Whether the tests run in a browser of this machine that takes one session at a time, rather than
/// in one they connect to.
fn launches_one_at_a_time(browser: &ferridriver_config::test::BrowserConfig) -> bool {
  let launched = ferridriver::Product::named(&browser.browser);
  launched.is_some_and(|product| {
    product
      .lacks()
      .iter()
      .any(|lack| lack.feature == Feature::ParallelSessions)
  }) && browser.instance.is_none()
    && browser.use_options.connect_options.is_none()
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
  lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl TestHost for BrowserHost {
  fn worker_options(&self) -> &[&str] {
    WORKER_OPTIONS
  }

  fn configure(&self, config: &mut RunConfig) -> Result<(), String> {
    let before = settings(config);
    let from = before.as_deref().unwrap_or(&self.config);
    let is_merged =
      from.run.project.as_ref().map(|project| &project.name) == config.project.as_ref().map(|project| &project.name);
    let mut own = match &config.project {
      Some(project) if !is_merged => from.merge_project(project).map_err(|error| error.to_string())?,
      // The runner put what a test asks of its worker in `use`.
      _ if before.is_some() => {
        let asked = config.use_options.iter();
        let asked = asked.filter(|(key, value)| from.run.use_options.get(*key) != Some(value));
        let asked = asked.map(|(key, value)| (key.clone(), value.clone())).collect();
        let own = from.with_worker_options(&serde_json::Value::Object(asked));
        Box::new(own.map_err(|error| error.to_string())?)
      },
      _ => Box::new(from.clone()),
    };
    if config.project.is_some() && !is_merged {
      config.timeout = own.run.timeout;
      config.retries = own.run.retries.clone();
      config.output_dir.clone_from(&own.run.output_dir);
      config.fully_parallel = own.run.fully_parallel;
    }
    if launches_one_at_a_time(&own.browser) {
      // It has no headless mode, and takes one automation session at a time.
      own.browser.headless = own.browser.headless_override == Some(true);
      config.workers = Some(1);
    }
    own.run = RunConfig {
      host: HostValue::default(),
      ..config.clone()
    };
    match_own_files(&own, &mut config.test_match);
    own.run.test_match.clone_from(&config.test_match);
    config.use_options = used_options(&own);
    own.run.use_options.clone_from(&config.use_options);
    config.host = HostValue::new(*own);
    Ok(())
  }

  fn condition(&self, name: &str, config: &RunConfig) -> Option<bool> {
    use ferridriver_product::Condition;
    let browser = &settings(config)?.browser;
    let used = &browser.use_options;
    Some(match Condition::named(name)? {
      Condition::Browser(product) => browser.browser == product.name(),
      Condition::Channel(channel) => browser.channel.as_deref().is_some_and(|used| channel.is_called(used)),
      Condition::Headed => !browser.headless,
      Condition::Headless => browser.headless,
      Condition::Mobile => used.is_mobile == Some(true),
      Condition::Touch => used.has_touch == Some(true),
      Condition::Scheme(wanted) => used.color_scheme_fixture() == Some(wanted),
      Condition::Offline => used.offline == Some(true),
      Condition::BypassCsp => used.bypass_csp == Some(true),
      // The runner has answered those.
      Condition::Machine => return None,
    })
  }

  fn unable(&self, test: &TestCase, config: &RunConfig) -> Vec<String> {
    settings(config).map_or_default(|config| crate::needs::unmet(test, &config))
  }

  fn snapshot_template(&self, config: &RunConfig, kind: SnapshotKind) -> Option<String> {
    let matchers = &settings(config)?.matchers;
    match kind {
      SnapshotKind::Screenshot => matchers.screenshot.path_template.clone(),
      SnapshotKind::Aria => matchers.aria_snapshot.path_template.clone(),
      SnapshotKind::Snapshot => None,
    }
  }

  fn describe_config(&self, config: &RunConfig, document: &mut serde_json::Map<String, serde_json::Value>) {
    let Some(own) = settings(config) else { return };
    let json = |value: serde_json::Result<serde_json::Value>| value.unwrap_or_default();
    let servers = match &config.project {
      Some(project) => ProjectPart::read(project).map_or_default(|(own, _)| own.web_server),
      None => own.web_server.clone(),
    };
    if document.contains_key("use") {
      document.insert("use".into(), used_options(&own).into());
      // A config without projects is the one project, and its servers are the run's.
      if config.project.is_none() {
        return;
      }
    } else {
      let method = json(serde_json::to_value(own.update_source_method));
      document.insert("updateSourceMethod".into(), method);
    }
    document.insert("webServer".into(), json(serde_json::to_value(servers)));
  }

  fn start_run<'a>(&'a self, run: RunStart<'a>) -> HostFuture<'a, Result<(), TestFailure>> {
    Box::pin(self.start(run))
  }

  fn end_run(&self) -> HostFuture<'_, Result<(), TestFailure>> {
    Box::pin(self.end())
  }

  fn start_project<'a>(&'a self, project: &'a Arc<RunConfig>) -> HostFuture<'a, Result<(), TestFailure>> {
    Box::pin(self.start_servers_of(project))
  }

  fn end_project<'a>(&'a self, project: &'a Arc<RunConfig>) -> HostFuture<'a, Result<(), TestFailure>> {
    Box::pin(async move {
      self.stop_servers_of(project).await;
      Ok(())
    })
  }

  fn start_worker(&self, worker: &WorkerStart) -> Result<Arc<dyn WorkerHost>, TestFailure> {
    let config = settings(&worker.config).unwrap_or_else(|| Arc::clone(&self.config));
    let is_followed = config.command_line.follows_traces;
    let browser = self.browser_for(worker, &config).map_err(TestFailure::msg)?;
    Ok(Arc::new(BrowserWorker::new(
      worker.id,
      config,
      Arc::new(browser),
      held(&self.heal_hook).clone(),
      is_followed,
    )))
  }
}
