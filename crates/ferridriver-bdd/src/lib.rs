//! ferridriver-bdd: BDD/Cucumber/Gherkin support for ferridriver.
//!
//! This crate provides:
//! - Gherkin `.feature` file parsing and scenario expansion
//! - Cucumber expression step matching
//! - Step registry with proc macro registration (`#[given]`, `#[when]`, `#[then]`)
//! - Hook system with tag filtering
//! - Translation of Gherkin features into `TestPlan` for the core `TestRunner`
//! - 109 built-in step definitions covering navigation, interaction, assertions, etc.
//! - BDD-specific reporters (Gherkin terminal, Cucumber JSON, `JUnit`, JSON)
//!
//! # Quick Start
//!
//! Create a binary crate with custom steps and call `bdd_main!()`:
//!
//! ```ignore
//! use ferridriver_bdd::prelude::*;
//!
//! // Custom step definitions -- auto-registered via inventory
//! #[given("I am logged in as {string}")]
//! async fn login(world: &mut BrowserWorld, username: String) {
//!     world.page().goto("https://app.example.com/login").await.map_err(|e| step_err!("{e}"))?;
//!     world.page().locator("#email").fill(&username).await.map_err(|e| step_err!("{e}"))?;
//!     world.page().locator("#password").fill("secret").await.map_err(|e| step_err!("{e}"))?;
//!     world.page().locator("button[type=submit]").click().await.map_err(|e| step_err!("{e}"))?;
//! }
//!
//! #[then("I should see the dashboard")]
//! async fn see_dashboard(world: &mut BrowserWorld) {
//!     let loc = world.page().locator("[data-testid=dashboard]");
//!     ferridriver_test::expect::expect(&loc).to_be_visible().await.map_err(|e| step_err!("{e}"))?;
//! }
//!
//! // Entry point -- discovers .feature files, collects all steps, runs via TestRunner
//! ferridriver_bdd::bdd_main!();
//! ```
//!
//! Then run: `cargo test --test bdd -- --tags "@smoke"`

// Allow the proc macros to reference `ferridriver_bdd::` paths within this crate.
extern crate self as ferridriver_bdd;

// Re-export proc macros.
pub use ferridriver_bdd_macros::{after, before, given, param_type, step, then, when};

// Re-export inventory and core error/helper types so proc macro expansions
// work in downstream crates without an explicit direct dependency on `ferridriver`.
pub use ferridriver::FerriError;
#[doc(hidden)]
pub use ferridriver_test as __ferridriver_test;
pub use inventory;

use std::path::PathBuf;
use std::sync::Arc;

use ferridriver_test::config::{BddConfig, ProjectPart, TestConfig};
use ferridriver_test::model::TestPlan;
use ferridriver_test::tags::TagExpression;
use ferridriver_test::{Harness, HarnessRun};

pub use crate::snippet::SnippetStyle;
pub use crate::step::FromStepParam;

pub mod data_table;
pub mod dry_run;
pub mod element;
pub mod executor;
pub mod expression;
pub mod feature;
pub mod filter;
pub mod gherkin;
pub mod hook;
pub mod js;
pub mod messages;
pub mod param_type;
pub mod registry;
// Reporters have been unified into ferridriver_test::reporter (including bdd/ submodule).
pub mod scenario;
pub mod snippet;
pub mod step;
pub mod steps;
pub mod translate;
pub mod world;

/// Prelude: commonly used types for step definition files.
pub mod prelude {
  pub use crate::element::Element;
  pub use crate::step::{DataTable, FromStepParam, StepError, StepParam};
  pub use crate::step_err;
  pub use crate::world::BrowserWorld;

  // Re-export proc macros.
  pub use ferridriver_bdd_macros::{after, before, given, param_type, step, then, when};

  // Re-export ferridriver types commonly used in steps.
  pub use ferridriver::Page;
}

/// Convenience macro for creating step errors.
#[macro_export]
macro_rules! step_err {
  ($($arg:tt)*) => {
    $crate::step::StepError::from(format!($($arg)*))
  };
}

/// BDD test harness entry point.
///
/// Generates a `main()` that:
/// 1. Collects all `#[given]`/`#[when]`/`#[then]` steps via `inventory`
/// 2. Discovers and parses `.feature` files
/// 3. Translates scenarios into a `TestPlan`
/// 4. Runs via the core `TestRunner` (same worker pool, parallel dispatch,
///    retries, reporters as E2E and component tests)
///
/// # Usage
///
/// ```ignore
/// use ferridriver_bdd::prelude::*;
///
/// #[given("I do something")]
/// async fn my_step(world: &mut BrowserWorld) { /* ... */ }
///
/// ferridriver_bdd::bdd_main!();
///
/// // Or with the same harness `ferridriver_test::main!` hands out:
/// ferridriver_bdd::bdd_main!(|harness| harness.serve(start_my_app).run());
/// ```
///
/// Run with:
/// ```sh
/// cargo test -p my-bdd-tests                          # run all
/// cargo test -p my-bdd-tests -- --headed --workers 2  # headed, 2 workers
/// ```
///
/// Environment variables for BDD-specific config:
#[macro_export]
macro_rules! bdd_main {
  () => {
    $crate::__ferridriver_test::__default_harness_guard!("ferridriver_bdd::bdd_main!");
    fn main() -> ::std::process::ExitCode {
      $crate::run_bdd_harness()
    }
  };
  ($setup:expr) => {
    $crate::__ferridriver_test::__default_harness_guard!("ferridriver_bdd::bdd_main!");
    fn main() -> ::std::process::ExitCode {
      $crate::run_bdd_harness_with($setup)
    }
  };
}

/// Entry point called by `bdd_main!()`.
///
/// Discovers features, builds step registry, translates to `TestPlan`,
/// and runs via the core `TestRunner` with full parallel execution,
/// retries, sharding, and reporter support. Returns the run's exit status
/// for `main` to hand back to the process.
pub fn run_bdd_harness() -> std::process::ExitCode {
  run_bdd_harness_with(Harness::run)
}

/// Entry point called by `bdd_main!(|harness| ...)`: `setup` with a harness
/// that runs the feature files.
pub fn run_bdd_harness_with<F, Fut, R>(setup: F) -> std::process::ExitCode
where
  F: FnOnce(Harness) -> Fut,
  Fut: std::future::Future<Output = R>,
  R: ferridriver_test::IntoExitCode,
{
  ferridriver_test::run_harness_on(Harness::for_suite(|run| Box::pin(run_features(run))), setup)
}

/// Run the feature files that `run`'s config names, as a `bdd_main!` binary does. Answers the
/// exit status.
pub async fn run_features(mut run: Box<HarnessRun>) -> i32 {
  let is_listing = run.overrides.run.list_only;
  // Listing matches steps exactly as a dry run does, and like it never needs a browser or a
  // server.
  run.config.bdd.dry_run |= is_listing;
  if run.config.bdd.dry_run {
    run.config.web_server.clear();
    run.drop_servers();
  }
  let extensions = match js::bdd_extensions().await {
    Ok(extensions) => extensions,
    Err(problem) => {
      return run
        .fail(format!("Error: {problem}"), ferridriver_test::exit::FAILED)
        .await;
    },
  };
  let hooks = match crate::js::global_hooks(&run.config).await {
    Ok(hooks) => hooks,
    Err(e) => {
      let message = format!("Error: {}", e.message);
      return run.fail(message, ferridriver_test::exit::FAILED).await;
    },
  };
  let mut plans = match Box::pin(build_bdd_plans(&run.config, &extensions, None)).await {
    Ok(built) => built,
    Err(e) => return run.fail(e.to_string(), e.exit_code()).await,
  };
  if run.is_part() {
    return finish_sessions(run.take_part(hooks, plans.shared).await).await;
  }
  if let Some(tags) = &run.overrides.tags {
    match TagExpression::parse(tags) {
      Ok(tags) => plans.filter_by_tags(&tags),
      Err(error) => {
        eprintln!("Error: {error}");
        return ferridriver_test::exit::USAGE;
      },
    }
  }
  if plans.is_empty() && !is_listing {
    if run.overrides.run.pass_with_no_tests || run.config.run.pass_with_no_tests {
      return ferridriver_test::exit::PASSED;
    }
    eprintln!("Error: No tests found");
    return ferridriver_test::exit::FAILED;
  }
  let (strict, list_format) = (run.config.bdd.strict, run.list_format);
  // Boxed for the same reason as the run it is built from.
  let mut runner = Box::new(run.into_runner(hooks));
  runner.set_project_plans(plans.per_project);
  if is_listing {
    return list(&runner, &plans.shared, &plans.issues, strict, list_format);
  }
  finish_sessions(runner.run_with_signals(plans.shared).await).await
}

/// Tear down the step VMs still alive after the run. `code` is the run's
/// status, which a teardown that fails makes an infrastructure failure.
pub async fn finish_sessions(code: i32) -> i32 {
  match js::teardown_worker_sessions().await {
    Ok(()) => code,
    Err(error) => {
      eprintln!("Error: {error}");
      ferridriver_test::exit::worst(code, ferridriver_test::exit::INFRASTRUCTURE)
    },
  }
}

/// The tests that a run would execute, each scenario with the steps no
/// definition matches (or several do). Exits non-zero when a run would
/// fail on them: any ambiguous step, or an undefined one under `strict`.
/// The terse listing carries names only: nextest gives up on the whole
/// workspace when one binary fails to list, and the scenario fails anyway.
#[must_use]
pub fn list(
  runner: &ferridriver_test::runner::TestRunner,
  plan: &TestPlan,
  issues: &dry_run::StepIssues,
  strict: bool,
  format: ferridriver_test::ListFormat,
) -> i32 {
  use ferridriver_test::exit;
  if format == ferridriver_test::ListFormat::Terse {
    return match runner.validate_selection(plan) {
      Ok(()) => runner.print_terse_list(plan),
      Err(message) => {
        eprintln!("Error: {message}");
        exit::USAGE
      },
    };
  }
  let mut listed = match runner.validate_selection(plan).and_then(|()| runner.list(plan)) {
    Ok(listed) => listed,
    Err(message) => {
      eprintln!("Error: {message}");
      return exit::USAGE;
    },
  };
  let mut errors: Vec<ferridriver_test::listing::ListError> = Vec::new();
  let mut fatal = false;
  for test in &mut listed {
    let Some(found) = issues.get(&dry_run::issue_key(&test.id)) else {
      continue;
    };
    for issue in found {
      fatal |= issue.kind != "undefined" || strict;
      errors.push(ferridriver_test::listing::ListError {
        message: format!("{} step: {}{}", issue.kind, issue.keyword, issue.text),
        stable_id: Some(test.record.stable_id.clone()),
        file: Some(test.record.file.clone()),
        line: Some(issue.line),
      });
    }
    test.record.step_issues.clone_from(found);
  }
  if let Err(e) = ferridriver_test::listing::print(&listed, &errors, format == ferridriver_test::ListFormat::Json) {
    eprintln!("Error: could not write the listing: {e}");
    return exit::INFRASTRUCTURE;
  }
  if fatal { exit::FAILED } else { exit::PASSED }
}

/// Why a BDD plan could not be built, with the status that says so.
#[derive(Debug)]
pub enum PlanError {
  /// The configuration or a flag is wrong (a tag expression that does
  /// not parse): nothing could run.
  Usage(String),
  /// The suite itself is broken (a step bundle that does not compile).
  Suite(String),
}

impl PlanError {
  /// The process exit status for this failure.
  #[must_use]
  pub fn exit_code(&self) -> i32 {
    match self {
      Self::Usage(_) => ferridriver_test::exit::USAGE,
      Self::Suite(_) => ferridriver_test::exit::FAILED,
    }
  }
}

impl std::fmt::Display for PlanError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Self::Usage(message) | Self::Suite(message) => f.write_str(message),
    }
  }
}

impl std::error::Error for PlanError {}

/// The plans of one BDD run.
pub struct BddPlans {
  /// The plan every project without its own discovery narrows.
  pub shared: TestPlan,
  /// A plan per project that declares its own features, steps or tags.
  pub per_project: rustc_hash::FxHashMap<String, TestPlan>,
  /// Undefined and ambiguous steps, found when the config asks for a dry
  /// run (and so for `--list`); empty otherwise.
  pub issues: dry_run::StepIssues,
}

/// One corpus: its plan and, in a dry run, its step issues.
#[derive(Default)]
pub struct BddPlan {
  pub plan: TestPlan,
  pub issues: dry_run::StepIssues,
}

impl BddPlans {
  #[must_use]
  pub fn is_empty(&self) -> bool {
    self.shared.total_tests == 0 && self.per_project.values().all(|plan| plan.total_tests == 0)
  }

  /// Leave the scenarios that `expression` is for.
  pub fn filter_by_tags(&mut self, expression: &TagExpression) {
    for plan in std::iter::once(&mut self.shared).chain(self.per_project.values_mut()) {
      ferridriver_test::tags::filter_by_tags(plan, expression);
    }
  }
}

/// Build the plan every project shares, plus a plan of its own for each
/// project that declares one.
///
/// Which features a project runs, its `testMatch` says, and the runner narrows
/// the shared plan by it. A project with a `bdd` table of its own has other
/// steps, or reads the features in another way, so it gets a plan of its own,
/// which the runner is handed directly.
///
/// A config whose projects have none takes one discovery and one bundle, and
/// two projects that come to the same share a single build.
///
/// # Errors
///
/// Returns the message to print when a feature does not parse, a tag
/// expression neither, or the step graph does not bundle.
pub async fn build_bdd_plans(
  config: &TestConfig,
  extensions: &ferridriver_script::Extensions,
  only_features: Option<&[std::path::PathBuf]>,
) -> Result<BddPlans, PlanError> {
  let usage = |error: ferridriver_test::config::ReadError| PlanError::Usage(error.to_string());
  let mut own: Vec<(String, Box<TestConfig>)> = Vec::new();
  for project in &config.run.projects {
    let (part, _) = ProjectPart::read(project).map_err(usage)?;
    if part.bdd.is_some() {
      own.push((project.name.clone(), config.merge_project(project).map_err(usage)?));
    }
  }
  // Nothing narrows a plan that no project shares, and its steps may be nowhere.
  let is_shared = own.is_empty() || own.len() < config.run.projects.len();
  let BddPlan {
    plan: shared,
    mut issues,
  } = if is_shared {
    Box::pin(build_bdd_plan(config, extensions, only_features)).await?
  } else {
    BddPlan::default()
  };
  let mut per_project = rustc_hash::FxHashMap::default();
  let mut built: Vec<(BddConfig, Vec<PathBuf>, TestPlan)> = Vec::new();
  for (name, merged) in own {
    let files = features_of(&merged, only_features);
    let known = built
      .iter()
      .find(|(bdd, of, _)| *bdd == merged.bdd && *of == files)
      .map(|(.., plan)| plan.clone());
    let plan = if let Some(plan) = known {
      plan
    } else {
      let corpus = Box::pin(build_bdd_plan(&merged, extensions, only_features)).await?;
      issues.extend(corpus.issues);
      built.push((merged.bdd.clone(), files, corpus.plan.clone()));
      corpus.plan
    };
    per_project.insert(name, plan);
  }
  Ok(BddPlans {
    shared,
    per_project,
    issues,
  })
}

/// The feature files of `config`, or those of `only` among them.
fn features_of(config: &TestConfig, only: Option<&[PathBuf]>) -> Vec<PathBuf> {
  let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
  let mut files = ferridriver_test::files::discover(config, &cwd, ferridriver_test::files::is_feature);
  if let Some(only) = only.filter(|only| !only.is_empty()) {
    let only: Vec<PathBuf> = only.iter().map(|path| cwd.join(path)).collect();
    files.retain(|file| only.contains(file));
  }
  // Tags in a path, messages and reports go by where a file is in the project.
  let relative = files
    .iter()
    .map(|file| file.strip_prefix(&cwd).unwrap_or(file).to_path_buf());
  relative.collect()
}

/// Build a BDD test plan from disk: discover + parse features (narrowed
/// to `only_features` when given) and translate through the Rust step
/// registry or the bundled JS/TS step graph.
///
/// # Errors
///
/// As [`build_bdd_plans`], of which this is the single-corpus half.
pub async fn build_bdd_plan(
  config: &TestConfig,
  extensions: &ferridriver_script::Extensions,
  only_features: Option<&[PathBuf]>,
) -> Result<BddPlan, PlanError> {
  let files = features_of(config, only_features);
  if files.is_empty() {
    return Ok(BddPlan::default());
  }
  let mut corpus = Box::pin(plan_of(config, extensions, files)).await?;
  if config.bdd.order == ferridriver_test::config::BddOrder::Reverse {
    let plan = &mut corpus.plan;
    plan.keeps_order = true;
    plan.suites.reverse();
    plan.suites.iter_mut().for_each(|suite| suite.tests.reverse());
  }
  Ok(corpus)
}

/// The plan of the features `files`.
async fn plan_of(
  config: &TestConfig,
  extensions: &ferridriver_script::Extensions,
  files: Vec<PathBuf>,
) -> Result<BddPlan, PlanError> {
  let js_globs = config.bdd.steps.as_slice();
  // Parsed once per plan, and the tag expression with it: an invalid
  // `tags` of `[test.bdd]` or of a project fails the run naming the
  // problem rather than quietly selecting everything.
  let tags = |expression: Option<&String>| {
    let parsed = expression.map(|expression| TagExpression::parse(expression));
    let parsed = parsed.transpose();
    parsed.map_err(|e| PlanError::Usage(format!("invalid tag expression: {e}")))
  };
  let options = crate::scenario::ExpandOptions {
    examples_title_format: config.bdd.examples_title_format.clone(),
    tag_filter: tags(config.bdd.tags.as_ref())?,
    retry_filter: tags(config.bdd.retry_tags.as_ref())?,
  };
  let feature_set = feature::FeatureSet::parse_with_language(files, config.bdd.language.as_deref())
    .map_err(|e| PlanError::Usage(format!("feature discovery error: {e}")))?;
  let root = ferridriver_test::identity::root(&config.run);
  if js_globs.is_empty() && extensions.test.is_empty() {
    let registry = Arc::new(config_registry(config));
    refuse_missing(config, &feature_set, &registry, &options, snippet::SnippetStyle::Rust)?;
    let (mut plan, issues) = if config.bdd.dry_run {
      dry_run::translate(&feature_set, &registry, config, &options, true)
    } else {
      (
        translate::translate_features(&feature_set, &registry, config, &options),
        dry_run::StepIssues::default(),
      )
    };
    plan.anchor(&root);
    Ok(BddPlan { plan, issues })
  } else {
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    // The whole step graph as one module, compiled once per plan build.
    let bundle = js::bundle_steps_with(js_globs, &extensions.test, &cwd)
      .await
      .map_err(|e| PlanError::Suite(format!("step bundle error: {e}")))?;
    let setup = js::BddSessionSetup {
      world_parameters: config.bdd.world_parameters.clone(),
      open_use_keys: Arc::from([]),
      extensions: extensions.clone(),
      builtin_steps: config.bdd.builtin_steps,
      match_keywords: config.bdd.match_keywords,
      isolate: config.bdd.isolate,
      worker_index: None,
      default_step_timeout_ms: Some(config.step_timeout()),
      cleanup_timeout_ms: config.run.timeout,
      browser_name: config.browser.browser.clone(),
      project_name: config.run.name.clone(),
      ..Default::default()
    };
    let (mut plan, issues) = if config.bdd.dry_run {
      let registry = js::collect_step_registry(bundle, &cwd, &setup)
        .await
        .map_err(|e| PlanError::Suite(format!("step bundle error: {e}")))?;
      dry_run::translate_with_style(
        &feature_set,
        &registry,
        config,
        &options,
        false,
        snippet::SnippetStyle::TypeScript,
      )
    } else {
      // Probe the step bundle once (no hooks, no browser) so each scenario's
      // `fixture_requests` is accurate — activating ContextPool prewarming for
      // browser scenarios while keeping pure-data scenarios browserless. If
      // the probe fails (e.g. a step file intentionally throws on load), fall
      // back to `None` so the worker reports the error through the configured
      // reporters.
      let probe = js::collect_plan_probe(Arc::clone(&bundle), &cwd, &setup).await.ok();
      if let Some(probe) = &probe {
        let style = snippet::SnippetStyle::TypeScript;
        refuse_missing(config, &feature_set, probe.registry(), &options, style)?;
      }
      (
        js::translate_features_js_with_probe(
          &feature_set,
          config,
          &bundle,
          &cwd,
          extensions.clone(),
          &options,
          probe.as_ref(),
        ),
        dry_run::StepIssues::default(),
      )
    };
    plan.anchor(&root);
    Ok(BddPlan { plan, issues })
  }
}

/// Under `missingSteps = "fail-on-gen"` a run with undefined steps does not
/// start.
fn refuse_missing(
  config: &TestConfig,
  feature_set: &feature::FeatureSet,
  registry: &registry::StepRegistry,
  options: &scenario::ExpandOptions,
  style: snippet::SnippetStyle,
) -> Result<(), PlanError> {
  if config.bdd.dry_run || config.bdd.missing_steps != ferridriver_test::config::MissingSteps::FailOnGen {
    return Ok(());
  }
  let missing = dry_run::undefined_steps(feature_set, registry, options, style);
  if missing.is_empty() {
    return Ok(());
  }
  Err(PlanError::Suite(format!(
    "{} step(s) without a definition:\n\n{}",
    missing.len(),
    missing.join("\n\n")
  )))
}

/// The steps written in Rust, as `config` has them.
fn config_registry(config: &TestConfig) -> registry::StepRegistry {
  let mut registry = registry::StepRegistry::with_builtin_steps(config.bdd.builtin_steps);
  registry.set_match_keywords(config.bdd.match_keywords);
  registry
}

/// One registered step definition returned by [`collect_listed_steps`] for
/// `ferridriver test --list-steps`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ListedStep {
  pub kind: String,
  pub expression: String,
  pub file: String,
  pub line: u32,
}

/// Collect all registered BDD step definitions (built-in and/or custom JS/TS)
/// with their kind, expression, and source location for `--list-steps`.
///
/// # Errors
///
/// When the JS/TS step bundle fails to discover, bundle, or evaluate.
pub async fn collect_listed_steps(config: &TestConfig) -> Result<Vec<ListedStep>, PlanError> {
  let js_globs = config.bdd.steps.as_slice();
  let extensions = js::bdd_extensions().await.map_err(PlanError::Suite)?;

  let registry = if js_globs.is_empty() && extensions.test.is_empty() {
    config_registry(config)
  } else {
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let bundle = js::bundle_steps_with(js_globs, &extensions.test, &cwd)
      .await
      .map_err(|e| PlanError::Suite(format!("step bundle error: {e}")))?;
    let setup = js::BddSessionSetup {
      world_parameters: config.bdd.world_parameters.clone(),
      open_use_keys: Arc::from([]),
      extensions: extensions.clone(),
      builtin_steps: config.bdd.builtin_steps,
      match_keywords: config.bdd.match_keywords,
      isolate: config.bdd.isolate,
      worker_index: None,
      default_step_timeout_ms: Some(config.step_timeout()),
      cleanup_timeout_ms: config.run.timeout,
      browser_name: config.browser.browser.clone(),
      project_name: config.run.name.clone(),
      ..Default::default()
    };
    js::collect_step_registry(bundle, &cwd, &setup)
      .await
      .map_err(|e| PlanError::Suite(format!("step bundle error: {e}")))?
  };

  Ok(
    registry
      .steps()
      .iter()
      .map(|s| ListedStep {
        kind: s.kind.to_string(),
        expression: s.expression.clone(),
        file: s.location.file.to_string(),
        line: s.location.line,
      })
      .collect(),
  )
}

#[cfg(test)]
mod macro_tests {
  use std::sync::Arc;
  use std::sync::atomic::{AtomicBool, Ordering};

  use crate::prelude::*;

  static STEP_HOOK_RAN: AtomicBool = AtomicBool::new(false);
  static NEG_ORDER_HOOK_RAN: AtomicBool = AtomicBool::new(false);

  #[param_type(name = "__macro_doubled", regex = r"\d+")]
  fn parse_macro_doubled(raw: &str) -> StepParam {
    StepParam::Int(raw.parse::<i64>().unwrap_or(0) * 2)
  }

  #[given("__macro_test custom world with {int} and {word} and {__macro_doubled}")]
  async fn custom_world_typed_params(
    ctx: &mut BrowserWorld,
    count: u32,
    flag: bool,
    doubled: i32,
  ) -> Result<(), StepError> {
    ctx.set_var("res", format!("{count}:{flag}:{doubled}"));
    Ok(())
  }

  #[when("__macro_test table and docstring")]
  async fn table_and_doc(ctx: &mut BrowserWorld, rows: Option<&DataTable>, doc_string: Option<&str>) {
    let row_count = rows.map_or(0, DataTable::len);
    let doc = doc_string.unwrap_or("");
    ctx.set_var("td", format!("{row_count}:{doc}"));
  }

  #[before(scenario, tags = "@__macro_test_tag", order = -10)]
  async fn macro_before_neg_order(ctx: &mut BrowserWorld) -> Result<(), crate::FerriError> {
    NEG_ORDER_HOOK_RAN.store(true, Ordering::SeqCst);
    ctx.set_var("hooked", "yes");
    Ok(())
  }

  #[after(step, tags = "@__macro_test_tag", order = 5)]
  async fn macro_after_step(ctx: &mut BrowserWorld, step_text: &str) {
    STEP_HOOK_RAN.store(true, Ordering::SeqCst);
    ctx.set_var("last_step", step_text);
  }

  #[given("__macro_test scoped", tags = "@game", lock = ["users", "orders"])]
  async fn scoped(_world: &mut BrowserWorld) {}

  #[test]
  fn a_step_may_be_for_some_scenarios_and_hold_locks() {
    let registry = crate::registry::StepRegistry::build();
    let step = registry.find_match("__macro_test scoped").unwrap().def;
    assert_eq!(step.options.locks, ["users", "orders"]);
    assert_eq!(
      step.options.tags.as_ref().map(ToString::to_string).as_deref(),
      Some("@game")
    );
  }

  #[tokio::test]
  async fn proc_macros_expand_and_execute_end_to_end() {
    let registry = Arc::new(crate::registry::StepRegistry::build());
    let test_info = Arc::new(ferridriver_test::model::TestInfo::new_anonymous());
    let request = Arc::new(ferridriver::http_client::HttpClient::new(
      ferridriver::http_client::HttpClientOptions::default(),
    ));
    let mut world =
      BrowserWorld::without_browser(test_info, request, ferridriver_test::config::BrowserConfig::default());

    let m = registry
      .find_match("__macro_test custom world with 7 and true and 21")
      .unwrap();
    (m.def.handler)(&mut world, m.params, None, None).await.unwrap();
    assert_eq!(world.var("res"), Some("7:true:42"));

    let m2 = registry.find_match("__macro_test table and docstring").unwrap();
    let tbl = DataTable::new(vec![vec!["a".into()], vec!["b".into()]]);
    (m2.def.handler)(&mut world, m2.params, Some(&tbl), Some("payload"))
      .await
      .unwrap();
    assert_eq!(world.var("td"), Some("2:payload"));

    let tags = vec!["@__macro_test_tag".to_string()];
    registry
      .hooks()
      .run_scenario(
        crate::hook::HookPoint::BeforeScenario,
        &mut world,
        &tags,
        &crate::executor::NoopObserver,
      )
      .await
      .unwrap();
    assert!(NEG_ORDER_HOOK_RAN.load(Ordering::SeqCst));
    assert_eq!(world.var("hooked"), Some("yes"));

    registry
      .hooks()
      .run_step(crate::hook::HookPoint::AfterStep, &mut world, "hello step", &tags)
      .await
      .unwrap();
    assert!(STEP_HOOK_RAN.load(Ordering::SeqCst));
    assert_eq!(world.var("last_step"), Some("hello step"));
  }
}
