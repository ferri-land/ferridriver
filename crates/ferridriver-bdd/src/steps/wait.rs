//! Steps wait for what they need on their own. This is for what takes longer.

use std::time::Duration;

use ferridriver_bdd_macros::step;
use ferridriver_test::expect::POLL_INTERVALS;

use crate::step::StepError;

/// Retry an assertion step until it passes or the timeout is reached.
/// Example: `Then within 30 seconds, I should see "Ready"`
///
/// Reuses the live `BrowserWorld` across retry attempts so variables, typed
/// state (dialogs, downloads, API responses),
/// `feature_dir`, data tables, and docstrings are preserved.
#[step(regex = r#"^within (\d+) seconds?, (.+)$"#)]
async fn within_seconds(
  world: &mut BrowserWorld,
  timeout_secs: String,
  inner_step: String,
  table: Option<&DataTable>,
  docstring: Option<&str>,
) {
  let timeout_secs: u64 = timeout_secs
    .parse()
    .map_err(|e| StepError::from(format!("invalid timeout: {e}")))?;

  let timeout = Duration::from_secs(timeout_secs);
  let registry = world
    .registry_arc()
    .ok_or_else(|| StepError::from("step registry not available for retry step"))?;

  // Pre-match the inner step once to validate it exists.
  let step_match = world
    .find_step(&registry, &inner_step, None)
    .map_err(|e| StepError::from(format!("inner step not found: {e}")))?;
  let handler = std::sync::Arc::clone(&step_match.def.handler);
  let params = step_match.params;

  if timeout.is_zero() {
    handler(world, params, table, docstring).await?;
    return Ok(());
  }

  let deadline = tokio::time::Instant::now() + timeout;
  let mut attempt = 0_usize;
  let mut last_err: Option<StepError> = None;

  loop {
    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
    match tokio::time::timeout(remaining, handler(world, params.clone(), table, docstring)).await {
      Ok(Ok(())) => break,
      Ok(Err(err)) => {
        if err.is_pending() || err.is_skipped() {
          return Err(err);
        }
        last_err = Some(err);
      },
      Err(_) => {
        let err =
          last_err.unwrap_or_else(|| StepError::from(format!("step \"{inner_step}\" timed out after {timeout_secs}s")));
        return Err(StepError {
          message: format!("{} (timed out after {timeout_secs}s)", err.message),
          ..err
        });
      },
    }

    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
    if remaining.is_zero() {
      let err =
        last_err.unwrap_or_else(|| StepError::from(format!("step \"{inner_step}\" timed out after {timeout_secs}s")));
      return Err(StepError {
        message: format!("{} (timed out after {timeout_secs}s)", err.message),
        ..err
      });
    }

    let delay_ms = POLL_INTERVALS
      .get(attempt)
      .copied()
      .or_else(|| POLL_INTERVALS.last().copied())
      .unwrap_or(250);
    attempt = attempt.saturating_add(1);
    let sleep_for = Duration::from_millis(delay_ms).min(remaining);
    if !sleep_for.is_zero() {
      ferridriver::abort::sleep(sleep_for).await;
    }
    if ferridriver::abort::current().is_some_and(|s| s.is_aborted()) {
      return Err(StepError::from("step aborted"));
    }
  }
}
