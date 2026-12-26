//! Test files in TypeScript and JavaScript for the ferridriver test runner.
//!
//! `ferrijs-test` turns them into a plan and runs them. This finds the files and says what a
//! realm of ferridriver is.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use ferridriver_script::ferrijs_test::{JsFrontend, Realm, RealmFactory, TestApi, TestFiles};
use ferridriver_script::{RunContext, ScriptEngineConfig, TestSurface};
use ferridriver_test::config::{CliOverrides, FilePattern, TestConfig};
use ferridriver_test::discovery::FileMatcher;
use ferridriver_test::model::TestPlan;

pub use ferridriver_script::ferrijs_test::SessionPool;

/// The `[scripting]` sandbox caps the test VM runs with. Set once by
/// the `ferridriver test` entry point from resolved config; unset ⇒
/// locked down ([`ferridriver_script::ScriptCaps::default`]).
static TEST_SCRIPT_CAPS: OnceLock<ferridriver_script::ScriptCaps> = OnceLock::new();

/// Install the test VM sandbox caps. Call before the run; idempotent
/// (first set wins).
pub fn set_test_script_caps(caps: ferridriver_script::ScriptCaps) {
  let _ = TEST_SCRIPT_CAPS.set(caps);
}

/// Declared sidecar specs the test VM exposes as
/// `sidecars.connect(name)`. Same threading as
/// [`set_test_script_caps`].
static TEST_SIDECARS: OnceLock<Vec<ferridriver_script::sidecar::SidecarSpec>> = OnceLock::new();

pub fn set_test_sidecars(sidecars: Vec<ferridriver_script::sidecar::SidecarSpec>) {
  let _ = TEST_SIDECARS.set(sidecars);
}

/// What the extensions bring to the test VMs, as [`set_test_script_caps`] is
/// threaded. Unset is none, which is what a harness binary with no config gets.
static TEST_EXTENSIONS: std::sync::RwLock<Option<ferridriver_script::Extensions>> = std::sync::RwLock::new(None);

pub fn set_test_extensions(extensions: ferridriver_script::Extensions) {
  *TEST_EXTENSIONS
    .write()
    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(extensions);
}

/// What `--watch` and `--ui` load the extensions with before each cycle after the
/// first.
static RELOAD_EXTENSIONS: OnceLock<ferridriver_script::ReloadExtensions> = OnceLock::new();

pub fn set_test_extension_reload(reload: ferridriver_script::ReloadExtensions) {
  let _ = RELOAD_EXTENSIONS.set(reload);
}

/// The bindings every test VM installs — the collection session and each
/// worker alike, because a fixture or matcher an extension contributes
/// has to exist where tests are COLLECTED as well as where they run.
fn test_extensions() -> ferridriver_script::Extensions {
  let set = TEST_EXTENSIONS
    .read()
    .unwrap_or_else(std::sync::PoisonError::into_inner);
  set.clone().unwrap_or_default()
}

fn test_caps() -> ferridriver_script::ScriptCaps {
  ferridriver_script::global_hooks::caps_with_suite_env(TEST_SCRIPT_CAPS.get().cloned().unwrap_or_default())
}

/// [`test_caps`] for tests that are given `variables`.
fn test_caps_with(variables: &Variables) -> ferridriver_script::ScriptCaps {
  ferridriver_script::global_hooks::caps_reading(test_caps(), variables.keys().cloned())
}

/// Environment variables only these tests see.
pub type Variables = BTreeMap<String, String>;

/// Makes the realms of a plan: the one its tests are collected in and those of the workers
/// alike, since a fixture or a matcher that an extension brings has to be in both.
struct SuiteRealms {
  cwd: PathBuf,
  variables: Variables,
}

impl SuiteRealms {
  /// What a realm is made with now. The address of a server that the run has started, and what
  /// `globalSetup` put in the environment, are known by then.
  fn parts(&self) -> (ScriptEngineConfig, RunContext) {
    let own = self.variables.iter().map(|(name, value)| (name.clone(), value.clone()));
    let config = ScriptEngineConfig {
      sidecars: TEST_SIDECARS.get().cloned().unwrap_or_default(),
      env: ferridriver_test::config::run_env().into_iter().chain(own).collect(),
      ..ScriptEngineConfig::default()
    };
    let context = RunContext {
      vars: Arc::new(ferridriver_script::InMemoryVars::new()),
      script_root: self.cwd.clone(),
      artifacts: None,
      page: None,
      browser_context: None,
      request: None,
      browser: None,
      extensions: test_extensions(),
      caps: test_caps_with(&self.variables),
      session: None,
    };
    (config, context)
  }
}

impl RealmFactory for SuiteRealms {
  fn builder(&self) -> ferridriver_script::ferrijs::Builder {
    TestSurface.builder()
  }

  fn realm(&self) -> Realm {
    let (config, context) = self.parts();
    ferridriver_script::suite_realm(&config, &context)
  }

  fn script_globals(&self) -> &'static [&'static str] {
    TestSurface.script_globals()
  }

  fn test_specifiers(&self) -> Vec<String> {
    TestSurface.test_specifiers()
  }

  fn test_exports(&self) -> &'static [&'static str] {
    TestSurface.test_exports()
  }

  fn settle_use(&self, options: &mut serde_json::Map<String, serde_json::Value>) {
    TestSurface.settle_use(options);
  }

  fn install_test(&self, api: &TestApi<'_, '_>) -> ferridriver_script::ferrijs::js::Result<()> {
    TestSurface.install_test(api)
  }
}

/// Discover test entry files for the config's `testMatch` globs,
/// resolved against `cwd` (and `testDir` when set). `.feature` globs
/// belong to the BDD path and are skipped here; `testIgnore` prunes.
///
/// With projects, each collects its own files under its own `testDir`,
/// `testMatch` and `testIgnore` (falling back to the config's), as
/// Playwright's `collectFilesForProject` does, and the bundle holds every
/// project's; the runner then gives each project only its own.
///
/// A file `scriptMatch` also names is a script, not a test file.
#[must_use]
pub fn discover_test_files(config: &TestConfig, cwd: &Path) -> Vec<PathBuf> {
  let scripts = discover_script_files(config, cwd);
  let mut files = if config.run.projects.is_empty() {
    discover_sources(config, cwd, &config.run.test_match)
  } else {
    let mut files: Vec<PathBuf> = config
      .run
      .projects
      .iter()
      // Each has been read once, with the config.
      .filter_map(|project| config.merge_project(project).ok())
      .flat_map(|merged| {
        let merged = with_default_match(*merged);
        discover_sources(&merged, cwd, &merged.run.test_match)
      })
      .collect();
    files.sort();
    files.dedup();
    files
  };
  files.retain(|file| !scripts.contains(file));
  files
}

/// A config naming no test files of its own discovers Playwright's
/// default ones, unless it names only scripts.
fn with_default_match(mut config: TestConfig) -> TestConfig {
  if config.run.test_match.is_empty() && config.script_match.is_empty() {
    config.run.test_match = DEFAULT_TEST_MATCH.iter().map(|s| (*s).into()).collect();
  }
  config
}

/// Discover the files `scriptMatch` names, which run as plain scripts.
#[must_use]
pub fn discover_script_files(config: &TestConfig, cwd: &Path) -> Vec<PathBuf> {
  discover_sources(config, cwd, &config.script_match)
}

fn discover_sources<P: Clone + Into<FilePattern>>(config: &TestConfig, cwd: &Path, patterns: &[P]) -> Vec<PathBuf> {
  let base = match &config.run.test_dir {
    Some(dir) => cwd.join(dir),
    None => cwd.to_path_buf(),
  };
  let ignore = FileMatcher::new(&config.run.test_ignore);
  let git = config
    .run
    .respects_git_ignore()
    .then(|| ferridriver_test::git_ignore::GitIgnore::below(&base));
  // A path that leads out of the test directory names files on its own.
  let (elsewhere, within): (Vec<FilePattern>, Vec<FilePattern>) = patterns
    .iter()
    .map(|pattern| pattern.clone().into())
    .partition(|pattern| match pattern {
      FilePattern::Glob(glob) => Path::new(glob).is_absolute() || glob.starts_with(".."),
      FilePattern::RegExp(_) => false,
    });
  let mut files: Vec<PathBuf> = elsewhere
    .iter()
    .filter_map(|pattern| glob::glob(&base.join(pattern.to_string()).to_string_lossy()).ok())
    .flat_map(Iterator::flatten)
    .collect();
  let within = FileMatcher::new(&within);
  if !within.is_empty() {
    let left_out = |path: &Path, is_folder: bool| {
      (is_folder && ignore.covers(path)) || git.as_ref().is_some_and(|git| git.ignores(path, is_folder))
    };
    collect_files(&base, &left_out, &mut |file| {
      if within.matches(&file) {
        files.push(file);
      }
    });
  }
  files.retain(|file| ferridriver_script::is_source_file(file) && !ignore.matches(file));
  files.sort();
  files.dedup();
  files
}

/// Every file under `directory`, leaving out what Playwright's `collectFiles` does and what
/// `left_out` says of a path and whether it is a folder.
fn collect_files(directory: &Path, left_out: &impl Fn(&Path, bool) -> bool, found: &mut impl FnMut(PathBuf)) {
  let Ok(entries) = std::fs::read_dir(directory) else {
    return;
  };
  for entry in entries.flatten() {
    let path = entry.path();
    // Not through a linked directory, which may lead back here.
    if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
      let name = entry.file_name();
      if name != "node_modules" && name != ".git" && !left_out(&path, true) {
        collect_files(&path, left_out, found);
      }
    } else if path.is_file() && !left_out(&path, false) {
      found(path);
    }
  }
}

/// The plan for the files that `config` names, and the realms to tear down after its run.
/// `None` when it names none.
///
/// # Errors
///
/// When the files cannot be bundled or loaded, or what they declare makes no plan.
pub async fn build_ts_plan(config: &TestConfig, cwd: &Path) -> anyhow::Result<Option<(TestPlan, Arc<SessionPool>)>> {
  build_ts_plan_with(config, cwd, Variables::new()).await
}

/// What bundles and collects the test files of `cwd`, for tests that see `variables` in
/// `process.env` beside the run's own.
#[must_use]
pub fn frontend(cwd: &Path, variables: Variables) -> JsFrontend {
  let realms = SuiteRealms {
    cwd: cwd.to_path_buf(),
    variables,
  };
  JsFrontend::new(Arc::new(realms), "ferridriver")
    .with_bundler_options(ferridriver_script::bundle::bundler_options())
    .with_cache(ferridriver_script::bundle::bytecode_cache())
}

/// [`build_ts_plan`] for tests that see `variables` in `process.env` beside the run's own.
///
/// # Errors
///
/// As [`build_ts_plan`].
pub async fn build_ts_plan_with(
  config: &TestConfig,
  cwd: &Path,
  variables: Variables,
) -> anyhow::Result<Option<(TestPlan, Arc<SessionPool>)>> {
  let files = TestFiles {
    tests: discover_test_files(config, cwd),
    scripts: discover_script_files(config, cwd),
  };
  frontend(cwd, variables).plan_files(files, &config.run, cwd).await
}

/// Default discovery globs when neither config nor CLI narrowed them —
/// the Playwright convention.
const DEFAULT_TEST_MATCH: &[&str] = &["**/*.spec.ts", "**/*.test.ts"];

async fn global_hooks(
  config: &TestConfig,
  cwd: &Path,
) -> Result<ferridriver_test::model::TestHooks, ferridriver_script::ScriptError> {
  let realm = ferridriver_script::global_hooks::HookRealm {
    caps: test_caps(),
    sidecars: TEST_SIDECARS.get().cloned().unwrap_or_default(),
    extensions: test_extensions(),
  };
  ferridriver_script::global_hooks::load(config, cwd, realm).await
}

/// The `ferridriver test` entry point: resolve discovery globs, build
/// the plan, and run it through the core `TestRunner` — plain runs and
/// `--watch`/`--ui` (each cycle re-bundles and swaps in a fresh
/// session pool, tearing down the previous cycle's).
pub async fn run_ts_tests_with(mut config: TestConfig, overrides: CliOverrides) -> i32 {
  let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

  // Positional files narrow what the config's testMatch finds, as in
  // Playwright; the runner applies them per project (see
  // `ferridriver_test::discovery::FileFilter`).
  config = with_default_match(config);

  if overrides.ui || overrides.run.watch {
    return Box::pin(watch_ts_tests(config, overrides, cwd)).await;
  }

  let (plan, pool) = match build_ts_plan(&config, &cwd).await {
    Ok(Some(built)) => built,
    Ok(None) => {
      eprintln!(
        "Error: No tests found (testMatch: {:?}, scriptMatch: {:?})",
        config
          .run
          .test_match
          .iter()
          .map(ToString::to_string)
          .collect::<Vec<_>>(),
        config.script_match
      );
      return i32::from(!(overrides.run.pass_with_no_tests || config.run.pass_with_no_tests));
    },
    Err(e) => {
      eprintln!("{e}");
      return 1;
    },
  };
  let hooks = match global_hooks(&config, &cwd).await {
    Ok(hooks) => hooks,
    Err(e) => {
      eprintln!("Error: {}", e.message);
      return 1;
    },
  };
  let code = ferridriver_test::runner::TestRunner::with_hooks(config, hooks, overrides)
    .run_with_signals(plan)
    .await;
  pool.teardown().await;
  code
}

async fn watch_ts_tests(config: TestConfig, overrides: CliOverrides, cwd: PathBuf) -> i32 {
  let ui_mode = overrides.ui;
  let ui_port = overrides.ui_port;
  let factory_config = config.clone();
  let factory_cwd = cwd.clone();
  // Each watch cycle owns a fresh pool; the previous cycle's suspended
  // worker fixtures are resumed before its sessions drop.
  let live_pool: Arc<Mutex<Option<Arc<SessionPool>>>> = Arc::new(Mutex::new(None));
  let planned = Arc::new(std::sync::atomic::AtomicBool::new(false));
  let factory: ferridriver_test::runner::WatchPlanFactory = Box::new(move |_changed| {
    let config = factory_config.clone();
    let cwd = factory_cwd.clone();
    let live_pool = Arc::clone(&live_pool);
    let again = planned.swap(true, std::sync::atomic::Ordering::Relaxed);
    Box::pin(async move {
      let previous = live_pool
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
      if let Some(pool) = previous {
        pool.teardown().await;
      }
      if let Some(reload) = RELOAD_EXTENSIONS.get().filter(|_| again) {
        match reload().await {
          Ok(extensions) => set_test_extensions(extensions),
          Err(problem) => return ferridriver_test::runner::PlanBuild::failed(TestPlan::default(), problem),
        }
      }
      match build_ts_plan(&config, &cwd).await {
        Ok(Some((plan, pool))) => {
          *live_pool.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(pool);
          ferridriver_test::runner::PlanBuild::ok(plan)
        },
        Ok(None) => {
          eprintln!(
            "no test files found (testMatch: {:?}, scriptMatch: {:?})",
            config.run.test_match, config.script_match
          );
          ferridriver_test::runner::PlanBuild::ok(TestPlan::default())
        },
        Err(e) => ferridriver_test::runner::PlanBuild::failed(TestPlan::default(), e.to_string()),
      }
    })
  });
  let hooks = match global_hooks(&config, &cwd).await {
    Ok(hooks) => hooks,
    Err(e) => {
      eprintln!("Error: {}", e.message);
      return 1;
    },
  };
  let mut runner = ferridriver_test::runner::TestRunner::with_hooks(config, hooks, overrides);
  if ui_mode {
    runner.run_test_server(factory, cwd, None, ui_port).await
  } else {
    runner.run_watch(factory, cwd).await
  }
}
