//! `worker.run_test` and `worker.finish_suite`: single tests on workers that stay warm.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ferridriver::options::BrowserKind;
use serde::{Deserialize, Serialize};

use super::warm::{CachedSpecPlan, SlotWorker, SpecPlanKey, WarmWorkerKey, WorkerState};
use super::wire::{WorkerErrorCode, WorkerResponse};

const fn default_attempt() -> u32 {
  1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RunTestJobArgs {
  /// Path to the TypeScript/JavaScript test spec file.
  #[serde(alias = "spec_path", alias = "file")]
  pub spec_path: PathBuf,
  /// Optional test title (exact or substring match against test name / full title).
  #[serde(default, alias = "testTitle", alias = "test_title", alias = "name")]
  pub title: Option<String>,
  /// Optional stable test ID (`TestId::stable_id`).
  #[serde(default, alias = "test_id")]
  pub test_id: Option<String>,
  /// Optional explicit suite key override for `beforeAll` / `worker.finish_suite` tracking.
  #[serde(default, alias = "suite_key")]
  pub suite_key: Option<String>,
  /// Attempt number (1-indexed; defaults to 1).
  #[serde(default = "default_attempt")]
  pub attempt: u32,
  /// Persistent warm worker slot index (defaults to 0).
  #[serde(default)]
  pub slot: usize,
  /// Optional working directory for resolving spec imports.
  #[serde(default, alias = "work_dir")]
  pub work_dir: Option<PathBuf>,
  /// Optional project name used when matching `testId`.
  #[serde(default)]
  pub project: Option<String>,
  /// Optional browser kind override.
  #[serde(default)]
  pub browser: Option<BrowserKind>,
  /// Optional headless override.
  #[serde(default)]
  pub headless: Option<bool>,
  /// Optional per-test timeout override in milliseconds.
  #[serde(default, alias = "timeout_ms")]
  pub timeout_ms: Option<u64>,
  /// Optional extra environment variables applied for this test run.
  #[serde(default)]
  pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FinishSuiteArgs {
  /// Suite key whose `beforeAll` state and suite fixtures should be evicted.
  #[serde(alias = "suite_key")]
  pub suite_key: String,
  /// Optional worker slot index; when omitted, finishes `suite_key` across all warm workers.
  #[serde(default)]
  pub slot: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RunTestResultPayload {
  pub test_id: String,
  pub title: String,
  pub file: String,
  pub suite_key: String,
  pub status: String,
  pub passed: bool,
  pub duration_ms: u64,
  pub attempt: u32,
  pub should_retry: bool,
  pub needs_fresh_browser: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub error: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub teardown_error: Option<String>,
  pub dispatched_count: u64,
  pub active_suites: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FinishSuiteResultPayload {
  pub suite_key: String,
  pub workers_checked: usize,
  pub active_suites: usize,
}

fn test_status_label(status: ferridriver_test::model::TestStatus) -> &'static str {
  match status {
    ferridriver_test::model::TestStatus::Passed => "passed",
    ferridriver_test::model::TestStatus::Failed => "failed",
    ferridriver_test::model::TestStatus::TimedOut => "timedOut",
    ferridriver_test::model::TestStatus::Skipped => "skipped",
    ferridriver_test::model::TestStatus::Interrupted => "interrupted",
    ferridriver_test::model::TestStatus::Flaky => "flaky",
  }
}

pub(super) fn select_test_assignment(
  plan: &ferridriver_test::model::TestPlan,
  job: &RunTestJobArgs,
) -> Result<ferridriver_test::dispatcher::TestAssignment, (WorkerErrorCode, String)> {
  let project = job.project.as_deref().unwrap_or_default();
  let mut candidates: Vec<(&ferridriver_test::model::TestSuite, &ferridriver_test::model::TestCase)> = Vec::new();
  for suite in &plan.suites {
    for test in &suite.tests {
      candidates.push((suite, test));
    }
  }

  if candidates.is_empty() {
    return Err((
      WorkerErrorCode::InvalidArgs,
      format!("spec '{}' registered no tests", job.spec_path.display()),
    ));
  }

  let selected = if let Some(target_id) = job.test_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
    candidates
      .into_iter()
      .find(|(_, tc)| tc.id.stable_id(project) == target_id || tc.id.full_name() == target_id)
      .ok_or_else(|| {
        (
          WorkerErrorCode::InvalidArgs,
          format!("testId '{target_id}' not found in spec '{}'", job.spec_path.display()),
        )
      })?
  } else if let Some(target_title) = job.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
    candidates
      .iter()
      .copied()
      .find(|(_, tc)| tc.id.name == target_title || tc.id.full_name() == target_title)
      .or_else(|| {
        let needle = target_title.to_ascii_lowercase();
        candidates
          .into_iter()
          .find(|(_, tc)| tc.id.full_name().to_ascii_lowercase().contains(&needle))
      })
      .ok_or_else(|| {
        (
          WorkerErrorCode::InvalidArgs,
          format!(
            "test title '{target_title}' not found in spec '{}'",
            job.spec_path.display()
          ),
        )
      })?
  } else if candidates.len() == 1 {
    candidates[0]
  } else {
    return Err((
      WorkerErrorCode::InvalidArgs,
      format!(
        "spec '{}' contains {} tests; pass `title` or `testId` to select one",
        job.spec_path.display(),
        candidates.len()
      ),
    ));
  };

  let (suite, raw_test) = selected;
  let mut test = raw_test.clone();
  if let Some(timeout_ms) = job.timeout_ms {
    test.timeout = Some(Duration::from_millis(timeout_ms));
  }
  let suite_key = job.suite_key.as_deref().map(str::trim).filter(|s| !s.is_empty());
  let scope = suite_key.map_or_else(
    || Arc::clone(&suite.scope),
    |key| {
      Arc::new(ferridriver_test::model::SuiteScope {
        key: key.to_owned(),
        ..(*suite.scope).clone()
      })
    },
  );

  Ok(ferridriver_test::dispatcher::TestAssignment {
    test,
    attempt: job.attempt.max(1),
    scope,
  })
}

fn build_worker_test_config(
  state: &WorkerState,
  spec_path: &Path,
  browser_kind: BrowserKind,
  headless: bool,
  job: &RunTestJobArgs,
) -> Result<ferridriver_test::config::TestConfig, (WorkerErrorCode, String)> {
  let overrides = ferridriver_test::config::CliOverrides {
    browser: Some(browser_kind.name().to_owned()),
    headless_override: Some(headless),
    base_url: job
      .env
      .get("FERRIDRIVER_BASE_URL")
      .or_else(|| job.env.get("BASE_URL"))
      .filter(|url| !url.is_empty())
      .cloned(),
    ..ferridriver_test::config::CliOverrides::default()
  };
  let mut test_config = ferridriver_test::config::resolve_config_from(*state.config.test.clone(), &overrides)
    .map_err(|e| (WorkerErrorCode::InvalidArgs, format!("test config error: {e}")))?;
  test_config.run.test_match = vec![spec_path.to_string_lossy().into_owned().into()];
  test_config.script_match.clear();
  test_config.run.projects.clear();
  test_config.browser.headless = headless;
  test_config.browser.headless_override = Some(headless);
  Ok(test_config)
}

async fn load_or_get_spec_plan(
  state: &WorkerState,
  key: SpecPlanKey,
  env: &BTreeMap<String, String>,
  test_config: &ferridriver_test::config::TestConfig,
) -> Result<ferridriver_test::model::TestPlan, (WorkerErrorCode, String)> {
  {
    let cache = state.spec_plans.lock().await;
    if let Some(entry) = cache.get(&key)
      && entry.env == *env
      && entry.session_pool.is_current()
    {
      return Ok(entry.plan.clone());
    }
  }

  let built = ferridriver_script::test_files::build_ts_plan_with(test_config, &key.work_dir, env.clone())
    .await
    .map_err(|e| (WorkerErrorCode::CompileError, format!("compiling spec: {e}")))?;
  let Some((plan, session_pool)) = built else {
    return Err((
      WorkerErrorCode::InvalidArgs,
      format!("no tests discovered in '{}'", key.spec.display()),
    ));
  };

  let evicted_pool = {
    let mut cache = state.spec_plans.lock().await;
    cache
      .insert(
        key,
        CachedSpecPlan {
          env: env.clone(),
          plan: plan.clone(),
          session_pool,
        },
      )
      .map(|old| old.session_pool)
  };
  if let Some(old_pool) = evicted_pool {
    old_pool.teardown().await;
  }
  Ok(plan)
}

pub(super) async fn get_or_spawn_warm_worker(
  state: &WorkerState,
  key: WarmWorkerKey,
  test_config: ferridriver_test::config::TestConfig,
) -> Result<Arc<tokio::sync::Mutex<SlotWorker>>, (WorkerErrorCode, String)> {
  let mut guard = state.warm_workers.lock().await;
  if let Some(existing) = guard.get(&key) {
    return Ok(Arc::clone(existing));
  }
  let warm = SlotWorker::new(key.slot, test_config).map_err(|error| {
    (
      WorkerErrorCode::BrowserUnavailable,
      format!("spawn warm worker: {error}"),
    )
  })?;
  let wrapped = Arc::new(tokio::sync::Mutex::new(warm));
  guard.insert(key, Arc::clone(&wrapped));
  Ok(wrapped)
}

pub(super) async fn handle_run_test(
  state: Arc<WorkerState>,
  job_id: u64,
  raw_args: serde_json::Value,
) -> WorkerResponse {
  let ran = Box::pin(run_job(&state, raw_args))
    .await
    .and_then(|payload| serde_json::to_value(payload).map_err(|error| (WorkerErrorCode::Internal, error.to_string())));
  match ran {
    Ok(payload) => WorkerResponse::ok(job_id, payload),
    Err((code, message)) => WorkerResponse::err(job_id, code, message),
  }
}

async fn run_job(
  state: &Arc<WorkerState>,
  raw_args: serde_json::Value,
) -> Result<RunTestResultPayload, (WorkerErrorCode, String)> {
  let invalid = |message: String| (WorkerErrorCode::InvalidArgs, message);
  let job: RunTestJobArgs = serde_json::from_value(raw_args).map_err(|error| invalid(error.to_string()))?;
  let canonical_spec = tokio::fs::canonicalize(&job.spec_path)
    .await
    .map_err(|error| invalid(format!("spec file '{}' not found: {error}", job.spec_path.display())))?;

  let (configured_browser, _) = state.config.mcp.browser_choices();
  let browser_kind = job.browser.or(configured_browser).unwrap_or(BrowserKind::Chromium);
  let is_headless = job.headless.unwrap_or_else(|| state.config.mcp.headless());
  let work_dir = job
    .work_dir
    .clone()
    .or_else(|| canonical_spec.parent().map(Path::to_path_buf))
    .or_else(|| std::env::current_dir().ok())
    .unwrap_or_else(|| PathBuf::from("."));

  let test_config = build_worker_test_config(state, &canonical_spec, browser_kind, is_headless, &job)?;
  let plan_key = SpecPlanKey {
    spec: canonical_spec,
    work_dir,
    browser: browser_kind.name(),
    headless: is_headless,
  };
  let plan = load_or_get_spec_plan(state, plan_key, &job.env, &test_config).await?;
  let assignment = select_test_assignment(&plan, &job)?;

  let key = WarmWorkerKey {
    slot: job.slot,
    browser: browser_kind.name(),
    headless: is_headless,
  };
  let warm_lock = Box::pin(get_or_spawn_warm_worker(state, key, test_config.clone())).await?;

  let project = job.project.as_deref().unwrap_or_default().to_owned();
  let suite_key = assignment.scope.key.clone();
  let mut warm = warm_lock.lock().await;
  warm
    .set_config(test_config)
    .map_err(|error| invalid(format!("test config error: {error}")))?;
  let single = warm.run_test(&assignment).await.map_err(|error| {
    (
      WorkerErrorCode::BrowserUnavailable,
      format!("spawn warm worker: {error}"),
    )
  })?;

  let mut errors = single.errors;
  if single.is_spent {
    errors.extend(warm.renew().await);
  }
  let teardown_error = (!errors.is_empty()).then(|| errors.join("; "));

  let dispatched_count = warm.dispatched();
  let active_suites = warm.active_suites();
  drop(warm);

  let outcome = &single.outcome;
  let status = test_status_label(outcome.status).to_owned();
  let passed = ferridriver_test::model::outcome_kind(&[outcome.status], outcome.expected_status)
    != ferridriver_test::model::TestOutcomeKind::Unexpected;
  Ok(RunTestResultPayload {
    test_id: outcome.test_id.stable_id(&project),
    title: outcome.test_id.full_name(),
    file: outcome.test_id.file.clone(),
    suite_key,
    status,
    passed,
    duration_ms: u64::try_from(outcome.duration.as_millis()).unwrap_or(u64::MAX),
    attempt: outcome.attempt,
    should_retry: single.should_retry,
    needs_fresh_browser: single.is_spent,
    error: outcome.error.as_ref().map(|e| e.message.clone()),
    teardown_error,
    dispatched_count,
    active_suites,
  })
}

pub(super) async fn handle_finish_suite(
  state: Arc<WorkerState>,
  job_id: u64,
  raw_args: serde_json::Value,
) -> WorkerResponse {
  let args: FinishSuiteArgs = match serde_json::from_value(raw_args) {
    Ok(parsed) => parsed,
    Err(err) => return WorkerResponse::err(job_id, WorkerErrorCode::InvalidArgs, err.to_string()),
  };
  let suite_key = args.suite_key.trim();
  if suite_key.is_empty() {
    return WorkerResponse::err(
      job_id,
      WorkerErrorCode::InvalidArgs,
      "worker.finish_suite requires a non-empty `suiteKey`",
    );
  }

  let matching_workers: Vec<Arc<tokio::sync::Mutex<SlotWorker>>> = {
    let guard = state.warm_workers.lock().await;
    guard
      .iter()
      .filter(|(key, _)| args.slot.is_none_or(|s| key.slot == s))
      .map(|(_, worker)| Arc::clone(worker))
      .collect()
  };

  let mut errors = Vec::new();
  let mut active_suites = 0usize;
  for worker_lock in &matching_workers {
    let mut warm = worker_lock.lock().await;
    errors.extend(warm.finish_suite(suite_key).await);
    active_suites += warm.active_suites();
  }

  if !errors.is_empty() {
    return WorkerResponse::err(job_id, WorkerErrorCode::ExecutionError, errors.join("; "));
  }

  let payload = FinishSuiteResultPayload {
    suite_key: suite_key.to_owned(),
    workers_checked: matching_workers.len(),
    active_suites,
  };
  match serde_json::to_value(payload) {
    Ok(val) => WorkerResponse::ok(job_id, val),
    Err(err) => WorkerResponse::err(job_id, WorkerErrorCode::Internal, err.to_string()),
  }
}
