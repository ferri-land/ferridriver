//! Polling for assertions about a browser, on [`ferrijs_expect::poll`].

use std::future::Future;
use std::time::Duration;

use ferridriver_config::test::{MatcherDefaults, RunExpect as ExpectConfig};

use crate::AssertionFailure;

pub use ferrijs_expect::poll::{
  DEFAULT_EXPECT_TIMEOUT, ExpectContext, MatchError, POLL_INTERVALS, current_expect_config, default_expect_timeout,
  set_default_expect_timeout, with_expect_config,
};

/// What the running test's `expect` block says of ferridriver's own matchers. Nothing outside a
/// test.
#[must_use]
pub fn matcher_defaults() -> MatcherDefaults {
  current_expect_config().map_or_default(|config| matcher_defaults_of(&config))
}

/// What `config` says of ferridriver's own matchers. One that was read has been checked for values
/// that its keys do not take.
#[must_use]
pub fn matcher_defaults_of(config: &ExpectConfig) -> MatcherDefaults {
  if config.other.is_empty() {
    return MatcherDefaults::default();
  }
  MatcherDefaults::read(config).map_or_default(|(defaults, _)| defaults)
}

/// Poll a condition until it passes or timeout. Delegates to
/// [`ferrijs_expect::poll::poll_until_with`] using ferridriver's task-local
/// abort signal and Playwright's `Locator:` header format.
///
/// # Errors
///
/// Returns an [`AssertionFailure`] built from the last [`MatchError`] when `check` has not passed
/// by `timeout` or the abort signal fired, unless `ctx.is_soft` and the running test's sink records
/// it.
pub async fn poll_until<F, Fut>(timeout: Duration, ctx: ExpectContext, check: F) -> Result<(), AssertionFailure>
where
  F: FnMut() -> Fut,
  Fut: Future<Output = Result<(), MatchError>>,
{
  let signal = ferridriver::abort::current();
  ferrijs_expect::poll::poll_until_with(
    timeout,
    ctx,
    true,
    check,
    move || signal.as_ref().is_some_and(ferridriver::abort::AbortSignal::is_aborted),
    ferridriver::abort::sleep,
  )
  .await
}

/// [`poll_until`] wrapped in a traced `expect.<method>` action span on
/// `page`'s context — the assertion appears in the trace with before /
/// after DOM snapshots, mirroring Playwright's expect tracing. Costs
/// nothing when the context is not being traced.
///
/// # Errors
///
/// As [`poll_until`].
pub async fn poll_traced<F, Fut>(
  page: Option<&ferridriver::Page>,
  params: serde_json::Value,
  timeout: Duration,
  ctx: ExpectContext,
  check: F,
) -> Result<(), AssertionFailure>
where
  F: FnMut() -> Fut,
  Fut: Future<Output = Result<(), MatchError>>,
{
  let span = match page {
    Some(page) => page.begin_expect_trace(ctx.method, params).await,
    None => None,
  };
  let result = ferridriver::trace::within_assertion(poll_until(timeout, ctx, check)).await;
  if let Some(span) = span
    && let Some(page) = page
  {
    page
      .finish_expect_trace(span, result.as_ref().err().map(|e| e.message.clone()))
      .await;
  }
  result
}
