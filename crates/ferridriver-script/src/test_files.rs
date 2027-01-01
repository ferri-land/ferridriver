//! Test files in TypeScript and JavaScript for the ferridriver test runner.
//!
//! `ferrijs-test` turns them into a plan and runs them. This finds the files and says what a
//! realm of ferridriver is.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use ferridriver_test::config::TestConfig;
use ferridriver_test::files;
use ferridriver_test::model::TestPlan;
use ferrijs_test::{JsFrontend, Realm, RealmFactory, TestApi, TestFiles};

use crate::{RunContext, ScriptEngineConfig, TestSurface};

pub use ferrijs_test::SessionPool;

/// The `[scripting]` sandbox caps the test VM runs with. Set once by
/// the `ferridriver test` entry point from resolved config; unset ⇒
/// locked down ([`crate::ScriptCaps::default`]).
static TEST_SCRIPT_CAPS: OnceLock<crate::ScriptCaps> = OnceLock::new();

/// Install the test VM sandbox caps. Call before the run; idempotent
/// (first set wins).
pub fn set_test_script_caps(caps: crate::ScriptCaps) {
  let _ = TEST_SCRIPT_CAPS.set(caps);
}

/// Declared sidecar specs the test VM exposes as
/// `sidecars.connect(name)`. Same threading as
/// [`set_test_script_caps`].
static TEST_SIDECARS: OnceLock<Vec<crate::sidecar::SidecarSpec>> = OnceLock::new();

pub fn set_test_sidecars(sidecars: Vec<crate::sidecar::SidecarSpec>) {
  let _ = TEST_SIDECARS.set(sidecars);
}

/// What the extensions bring to the test VMs, as [`set_test_script_caps`] is
/// threaded. Unset is none, which is what a harness binary with no config gets.
static TEST_EXTENSIONS: std::sync::RwLock<Option<crate::Extensions>> = std::sync::RwLock::new(None);

pub fn set_test_extensions(extensions: crate::Extensions) {
  *TEST_EXTENSIONS
    .write()
    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(extensions);
}

/// The bindings every test VM installs — the collection session and each
/// worker alike, because a fixture or matcher an extension contributes
/// has to exist where tests are COLLECTED as well as where they run.
fn test_extensions() -> crate::Extensions {
  let set = TEST_EXTENSIONS
    .read()
    .unwrap_or_else(std::sync::PoisonError::into_inner);
  set.clone().unwrap_or_default()
}

fn test_caps() -> crate::ScriptCaps {
  crate::global_hooks::caps_with_suite_env(TEST_SCRIPT_CAPS.get().cloned().unwrap_or_default())
}

/// [`test_caps`] for tests that are given `variables`.
fn test_caps_with(variables: &Variables) -> crate::ScriptCaps {
  crate::global_hooks::caps_reading(test_caps(), variables.keys().cloned())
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
      vars: Arc::new(crate::InMemoryVars::new()),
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
  fn builder(&self) -> ferrijs::Builder {
    TestSurface.builder()
  }

  fn realm(&self) -> Realm {
    let (config, context) = self.parts();
    crate::suite_realm(&config, &context)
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

  fn details(&self) -> &'static [&'static str] {
    TestSurface.details()
  }

  fn read_detail(&self, name: &str, value: serde_json::Value) -> Result<Vec<String>, String> {
    TestSurface.read_detail(name, value)
  }

  fn settle_use(&self, options: &mut serde_json::Map<String, serde_json::Value>) {
    TestSurface.settle_use(options);
  }

  fn complete_use(&self, options: &mut serde_json::Map<String, serde_json::Value>) {
    TestSurface.complete_use(options);
  }

  fn install_test(&self, api: &TestApi<'_, '_>) -> ferrijs::js::Result<()> {
    TestSurface.install_test(api)
  }
}

/// The scripts and the spec files of `config`. A file that `scriptMatch` names is a script.
fn files(config: &TestConfig, cwd: &Path) -> TestFiles {
  let scripts = files::matching(config, cwd, &config.script_match, crate::is_source_file);
  let mut tests = files::discover(config, cwd, crate::is_source_file);
  tests.retain(|file| !scripts.contains(file));
  TestFiles { tests, scripts }
}

/// The plan for the files that `config` names, and the realms to tear down after its run.
/// `None` when it names none.
///
/// # Errors
///
/// When the files cannot be bundled or loaded, or what they declare makes no plan.
pub async fn build_ts_plan(config: &TestConfig, cwd: &Path) -> anyhow::Result<Option<(TestPlan, Arc<SessionPool>)>> {
  Box::pin(build_ts_plan_with(config, cwd, Variables::new())).await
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
    .with_bundler_options(crate::bundle::bundler_options())
    .with_cache(crate::bundle::bytecode_cache())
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
  let files = files(config, cwd);
  let mut frontend = frontend(cwd, variables);
  if ferridriver_test::loads::wanted(config) {
    frontend = frontend.with_load_report();
  }
  let planned = frontend.plan_files(files, &config.run, cwd).await;
  if let Some(report) = frontend.load_report() {
    ferridriver_test::loads::publish(crate::loads::of(&report, cwd));
  }
  planned
}

/// The `globalSetup` and `globalTeardown` of `config`.
///
/// # Errors
///
/// When one of the files does not load.
pub async fn global_hooks(
  config: &TestConfig,
  cwd: &Path,
) -> Result<ferridriver_test::model::TestHooks, crate::ScriptError> {
  let realm = crate::global_hooks::HookRealm {
    caps: test_caps(),
    sidecars: TEST_SIDECARS.get().cloned().unwrap_or_default(),
    extensions: test_extensions(),
  };
  crate::global_hooks::load(config, cwd, realm).await
}
