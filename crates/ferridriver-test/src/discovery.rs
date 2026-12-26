//! The tests, hooks and fixtures of a Rust binary, which their macros register, as a plan.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub use ferrijs_test_runner::discovery::*;

use crate::config::TestConfig;
use crate::fixture::FixturePool;

use crate::model::{
  EachHook, ExpectedStatus, HookFn, Hooks, SuiteHookFn, SuiteScope, TestAnnotation, TestCase, TestFailure, TestId,
  TestInfo, TestPlan, TestSuite,
};

// ── Inventory-based registration (populated by #[ferritest] macro) ──

/// What the `#[ferritest]` proc macro submits via `inventory::submit!`.
pub struct TestRegistration {
  pub file: &'static str,
  /// Where the test function is written; reporters print it and a
  /// file's tests run in this order.
  pub line: u32,
  pub column: u32,
  /// Row of a `#[ferritest_each]` expansion (0 for a plain test), which
  /// orders the rows of one function after each other.
  pub index: u32,
  /// The `module_path!()` of the test function.
  /// Used to derive the suite name from the Rust module structure.
  pub module_path: &'static str,
  pub name: &'static str,
  pub fixture_requests: &'static [&'static str],
  /// Builder fn pointer (const-storable in the inventory static) so
  /// annotations can carry owned strings (tags, skip reasons).
  pub annotations: fn() -> Vec<TestAnnotation>,
  pub timeout_ms: Option<u64>,
  pub retries: Option<u32>,
  /// Raw JSON string for fixture/context overrides (viewport, locale, etc.)
  pub use_options: Option<&'static str>,
  pub test_fn: RegisteredSuiteFn,
}

inventory::collect!(TestRegistration);

/// The future a registered test or hook body returns.
pub type RegisteredFuture = Pin<Box<dyn Future<Output = Result<(), TestFailure>> + Send>>;
/// A registered test body, or a `before_all` / `after_all` hook.
pub type RegisteredSuiteFn = fn(FixturePool) -> RegisteredFuture;
/// A registered `before_each` / `after_each` hook.
pub type RegisteredEachFn = fn(FixturePool, Arc<TestInfo>) -> RegisteredFuture;

/// Hook kind tag for inventory registration (no closures — just the discriminant).
#[derive(Debug, Clone, Copy)]
pub enum HookKindTag {
  BeforeAll,
  AfterAll,
  BeforeEach,
  AfterEach,
}

/// What `#[before_all]` / `#[after_all]` / `#[before_each]` / `#[after_each]` submit.
pub struct HookRegistration {
  pub module_path: &'static str,
  /// Hooks of one kind run in the order they are written.
  pub line: u32,
  /// For `before_all/after_all`: `fn(FixturePool) -> Future<Result<(), TestFailure>>`
  pub suite_hook_fn: Option<RegisteredSuiteFn>,
  /// For `before_each/after_each`: `fn(FixturePool, Arc<TestInfo>) -> Future<Result<(), TestFailure>>`
  pub each_hook_fn: Option<RegisteredEachFn>,
  pub kind: HookKindTag,
}

inventory::collect!(HookRegistration);

/// What the `#[fixture]` proc macro submits via `inventory::submit!`.
///
/// `build` is a plain fn pointer (const-storable in the inventory static)
/// that constructs the heap-allocated [`crate::fixture::FixtureDef`] at collection time.
pub struct FixtureRegistration {
  pub name: &'static str,
  pub module_path: &'static str,
  pub build: fn() -> crate::fixture::FixtureDef,
}

inventory::collect!(FixtureRegistration);

/// What the `#[ferritest_suite]` proc macro submits via `inventory::submit!`.
/// Applies to the suite derived from `module_path` and to those inside it.
pub struct SuiteRegistration {
  pub module_path: &'static str,
  /// `None` keeps the mode of the module around it.
  pub mode: Option<crate::model::SuiteMode>,
  pub annotations: fn() -> Vec<TestAnnotation>,
  pub timeout_ms: Option<u64>,
  pub retries: Option<u32>,
  /// Raw JSON, as [`TestRegistration::use_options`].
  pub use_options: Option<&'static str>,
}

inventory::collect!(SuiteRegistration);

impl SuiteRegistration {
  /// Give `suite` what this declares, under what its tests already have:
  /// applied from the innermost module out, the closest one wins.
  fn apply_to(&self, suite: &mut TestSuite) {
    for test in &mut suite.tests {
      if test.timeout.is_none() {
        test.timeout = self.timeout_ms.map(std::time::Duration::from_millis);
      }
      if test.retries.is_none() {
        test.retries = self.retries.map(Into::into);
      }
      if let Some(options) = self.use_options {
        test.use_options = Some(options_under(options, test.use_options.take()));
      }
      test.annotations.splice(0..0, (self.annotations)());
    }
  }
}

/// `outer` with the keys of `inner` replacing its own.
fn options_under(outer: &str, inner: Option<serde_json::Value>) -> serde_json::Value {
  let mut merged: serde_json::Value = serde_json::from_str(outer).unwrap_or_default();
  match (&mut merged, inner) {
    (serde_json::Value::Object(merged), Some(serde_json::Value::Object(inner))) => merged.extend(inner),
    (_, Some(inner)) => return inner,
    (_, None) => {},
  }
  merged
}

/// Collect every `#[fixture]`-registered custom fixture into a defs map,
/// keyed by fixture name. Merged into the worker fixture pool so tests and
/// other fixtures can resolve them via `ctx.get::<T>(name)`.
#[must_use]
pub fn collect_rust_fixtures() -> rustc_hash::FxHashMap<String, crate::fixture::FixtureDef> {
  let mut defs = rustc_hash::FxHashMap::default();
  for reg in inventory::iter::<FixtureRegistration> {
    defs.insert(reg.name.to_string(), (reg.build)());
  }
  defs
}

/// The `#[ferritest]` functions that take a fixture which is not one of `known`, with the name of
/// that fixture.
pub(crate) fn tests_without_fixture<'a>(
  known: &'a std::collections::BTreeSet<&str>,
) -> impl Iterator<Item = (&'static TestRegistration, &'static str)> + 'a {
  inventory::iter::<TestRegistration>.into_iter().filter_map(|test| {
    let unknown = test.fixture_requests.iter().find(|name| !known.contains(**name));
    unknown.map(|name| (test, *name))
  })
}

/// Refuse two `#[fixture]` functions of one name: a parameter names its
/// fixture and nothing else, so only one of them could ever be meant.
///
/// # Errors
///
/// The duplicate, with the modules defining it.
pub(crate) fn check_fixture_names() -> Result<(), String> {
  unique_fixture_names(
    inventory::iter::<FixtureRegistration>
      .into_iter()
      .map(|reg| (reg.name, reg.module_path)),
  )
}

fn unique_fixture_names<'a>(fixtures: impl Iterator<Item = (&'a str, &'a str)>) -> Result<(), String> {
  let mut fixtures: Vec<(&str, &str)> = fixtures.collect();
  fixtures.sort_unstable();
  let duplicate = fixtures.windows(2).find(|pair| pair[0].0 == pair[1].0);
  match duplicate {
    None => Ok(()),
    Some(pair) => Err(format!(
      "fixture '{}' is defined in both `{}` and `{}`; fixture names are shared by the whole binary, so rename one",
      pair[0].0, pair[0].1, pair[1].1
    )),
  }
}

// ── Discovery ──

/// Derive suite name from `module_path!()`.
///
/// `module_path!()` expands to the MODULE path (it never includes the
/// function name), so `"my_crate::login_tests"` -> `"login_tests"`. We strip
/// only the crate root; the remainder is the suite. A top-level test (no
/// enclosing module) keeps the crate name as its suite.
fn suite_from_module_path(mp: &str) -> &str {
  mp.split_once("::").map_or(mp, |(_, rest)| rest)
}

/// Nesting depth of a `module_path!()` (0 for crate root, 1 for `crate::a`,
/// 2 for `crate::a::b`, etc.).
fn module_depth(mp: &str) -> usize {
  mp.matches("::").count()
}

/// Whether a hook or suite mode declared in `decl_module_path` applies to a
/// suite with name `suite_name`:
/// - crate-root declarations (no `"::"`) apply to every suite in the binary;
/// - module declarations apply to the exact module suite and any nested child
///   module (`suite.name == prefix || suite.name.starts_with("{prefix}::")`).
fn module_applies_to_suite(decl_module_path: &str, suite_name: &str) -> bool {
  if !decl_module_path.contains("::") {
    return true;
  }
  let prefix = suite_from_module_path(decl_module_path);
  suite_name == prefix
    || suite_name
      .strip_prefix(prefix)
      .is_some_and(|rest| rest.starts_with("::"))
}

/// The scope of every module that has tests, linked to the modules around
/// it, with the hooks and the mode declared in each.
///
/// A declaration at the root of any crate in the binary applies to every
/// test in it, so those share the one outermost scope.
#[derive(Default)]
struct ModuleScopes {
  built: rustc_hash::FxHashMap<String, Arc<SuiteScope>>,
}

impl ModuleScopes {
  fn of(&mut self, module_path: &str) -> Arc<SuiteScope> {
    let module = if module_path.contains("::") { module_path } else { "" };
    if let Some(scope) = self.built.get(module) {
      return Arc::clone(scope);
    }
    let parent = (!module.is_empty()).then(|| self.of(module.rsplit_once("::").map_or("", |(outer, _)| outer)));
    let declared_here = |path: &str| {
      if module.is_empty() {
        !path.contains("::")
      } else {
        path == module
      }
    };
    let scope = Arc::new(SuiteScope {
      key: module.to_string(),
      label: if module.is_empty() {
        String::new()
      } else {
        suite_from_module_path(module).to_string()
      },
      mode: inventory::iter::<SuiteRegistration>
        .into_iter()
        .filter(|reg| declared_here(reg.module_path))
        .find_map(|reg| reg.mode),
      hooks: declared_hooks(declared_here),
      parent,
      ..SuiteScope::default()
    });
    self.built.insert(module.to_string(), Arc::clone(&scope));
    scope
  }
}

/// The `inventory`-registered hooks of the module `declared_here` picks, in
/// the order they are written.
fn declared_hooks(declared_here: impl Fn(&str) -> bool) -> Hooks {
  let mut registered: Vec<&HookRegistration> = inventory::iter::<HookRegistration>
    .into_iter()
    .filter(|reg| declared_here(reg.module_path))
    .collect();
  registered.sort_by_key(|reg| (reg.module_path, reg.line));
  let mut hooks = Hooks::default();
  for reg in registered {
    let around_suite = reg.suite_hook_fn.map(|f| Arc::new(f) as SuiteHookFn);
    let around_test = reg.each_hook_fn.map(|f| EachHook::from(Arc::new(f) as HookFn));
    match reg.kind {
      HookKindTag::BeforeAll => hooks.before_all.extend(around_suite),
      HookKindTag::AfterAll => hooks.after_all.extend(around_suite),
      HookKindTag::BeforeEach => hooks.before_each.extend(around_test),
      HookKindTag::AfterEach => hooks.after_each.extend(around_test),
    }
  }
  hooks
}

/// Collect all registered tests and build a `TestPlan`.
pub fn collect_rust_tests(config: &TestConfig) -> TestPlan {
  let mut suites: rustc_hash::FxHashMap<String, TestSuite> = rustc_hash::FxHashMap::default();
  let mut scopes = ModuleScopes::default();

  // `inventory` yields registrations in link order, which is not source
  // order; Playwright runs a file's tests in the order they are written.
  let mut registrations: Vec<&TestRegistration> = inventory::iter::<TestRegistration>.into_iter().collect();
  registrations.sort_by_key(|reg| (reg.file, reg.line, reg.column, reg.index));

  for reg in registrations {
    let file = reg.file.to_string();
    // Derive suite name from module_path: strip the last segment (fn name).
    let suite_name = suite_from_module_path(reg.module_path);
    let suite_key = format!("{file}::{suite_name}");

    let test_fn_ptr = reg.test_fn;
    let test_case: TestCase = TestCase {
      declared: 0,
      prepare: None,
      metadata: None,
      id: TestId {
        root_path: None,
        repeat_each_index: 0,
        file: file.clone(),
        suite: Some(suite_name.to_string()),
        name: reg.name.to_string(),
        line: usize::try_from(reg.line).ok(),
        column: usize::try_from(reg.column).ok(),
      },
      test_fn: Arc::new(move |pool| test_fn_ptr(pool)),
      fixture_requests: reg.fixture_requests.iter().map(|s| (*s).to_string()).collect(),
      annotations: (reg.annotations)(),
      timeout: reg.timeout_ms.map(std::time::Duration::from_millis),
      retries: reg.retries.map(Into::into),
      expected_status: ExpectedStatus::Pass,
      use_options: reg.use_options.map(|s| serde_json::from_str(s).unwrap_or_default()),
    };

    let suite = suites.entry(suite_key).or_insert_with(|| TestSuite {
      name: suite_name.to_string(),
      file: file.clone(),
      tests: Vec::new(),
      annotations: Vec::new(),
      scope: scopes.of(reg.module_path),
      remote: None,
    });
    suite.tests.push(test_case);
  }

  // `#[ferritest_suite]` declarations, innermost module first.
  let mut declared: Vec<&SuiteRegistration> = inventory::iter::<SuiteRegistration>.into_iter().collect();
  declared.sort_by_key(|reg| (std::cmp::Reverse(module_depth(reg.module_path)), reg.module_path));
  for suite in suites.values_mut() {
    for reg in &declared {
      if module_applies_to_suite(reg.module_path, &suite.name) {
        reg.apply_to(suite);
      }
    }
  }

  let mut suites: Vec<TestSuite> = suites.into_values().collect();
  suites.sort_by(|a, b| {
    let first_line = |suite: &TestSuite| suite.tests.first().and_then(|t| t.id.line);
    (a.file.as_str(), first_line(a)).cmp(&(b.file.as_str(), first_line(b)))
  });
  let total_tests = suites.iter().map(|s| s.tests.len()).sum();

  let mut plan = TestPlan {
    suites,
    total_tests,
    ..TestPlan::default()
  };
  plan.anchor(&crate::identity::root(&config.run));
  plan
}
