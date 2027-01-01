//! A worker's browser, and the contexts that are made ahead for its tests.

use std::sync::Arc;

use ferridriver::heal::HealHook;
use ferrijs_test_runner::host::{AttemptHost, AttemptStart, FixtureDefs, HostFuture, WorkerHost};

use super::attempt::BrowserAttempt;
use super::browser::BrowserHandle;
use super::context_pool::ContextPool;
use super::resources::{
  TestBrowserResources, WORKER_BROWSER_LAUNCH, build_suite_fixture_defs, build_worker_browser_def,
};
use crate::config::TestConfig;
use crate::model::{TestFailure, TestInfo, TestStatus};

pub(super) struct BrowserWorker {
  pub(super) id: u32,
  pub(super) config: Arc<TestConfig>,
  pub(super) browser: Arc<BrowserHandle>,
  pub(super) contexts: Arc<ContextPool>,
  pub(super) heal_hook: Option<Arc<dyn HealHook>>,
  pub(super) live_traces: bool,
}

impl BrowserWorker {
  pub(super) fn new(
    id: u32,
    config: Arc<TestConfig>,
    browser: Arc<BrowserHandle>,
    heal_hook: Option<Arc<dyn HealHook>>,
    live_traces: bool,
  ) -> Self {
    let ahead = usize::try_from(config.contexts_ahead()).unwrap_or_default();
    Self {
      id,
      contexts: ContextPool::new(ahead),
      config,
      browser,
      heal_hook,
      live_traces,
    }
  }
}

impl WorkerHost for BrowserWorker {
  fn fixtures(&self) -> FixtureDefs {
    ["browser", WORKER_BROWSER_LAUNCH]
      .into_iter()
      .map(|name| (name.to_owned(), build_worker_browser_def(Arc::clone(&self.browser))))
      .collect()
  }

  /// Its context is not traced: a trace belongs to a test, and a hook has none to attach one to.
  fn scope_fixtures(&self, info: &Arc<TestInfo>) -> FixtureDefs {
    build_suite_fixture_defs(&Arc::new(TestBrowserResources::new(
      Arc::clone(&self.browser),
      Arc::clone(&self.config),
      None,
      info.output_dir.clone(),
      None,
      Arc::clone(&self.contexts),
      false,
      self.heal_hook.clone(),
    )))
  }

  fn start_attempt(&self, attempt: &AttemptStart<'_>) -> Option<Arc<dyn AttemptHost>> {
    Some(Arc::new(BrowserAttempt::new(self, attempt)))
  }

  fn expect_tests(&self, count: usize) {
    self.contexts.set_remaining_work(count);
  }

  /// A test that was cut short may still be acting on the browser. One that failed leaves a
  /// browser with a single context, the only one that the next test can have, in whatever state
  /// it was in.
  fn survives(&self, status: TestStatus) -> bool {
    match status {
      TestStatus::TimedOut | TestStatus::Interrupted => false,
      TestStatus::Failed => {
        let browser = self.browser.try_get();
        browser.is_none_or(|browser| browser.supports(ferridriver::Feature::Contexts))
      },
      _ => true,
    }
  }

  fn close(&self) -> HostFuture<'_, Result<(), TestFailure>> {
    Box::pin(async move {
      self.contexts.drain().await;
      let closed = self.browser.close().await;
      closed.map_err(|error| TestFailure::msg(format!("browser cleanup failed: {error}")))
    })
  }
}
