//! `console.*` of specs and steps.

use std::sync::{Arc, Mutex, PoisonError};

use crate::result::{ConsoleEntry, ConsoleLevel};
use ferridriver_test::model::TestInfo;
use ferrijs::ConsoleSink;

/// Takes what a worker's VM prints to the test that is running in it.
///
/// The console is installed per VM and the output is of a test, so whoever
/// runs one binds it first. What is printed with none bound goes nowhere.
#[derive(Default)]
pub struct TestConsole {
  target: Mutex<Option<Arc<TestInfo>>>,
}

impl std::fmt::Debug for TestConsole {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("TestConsole").finish_non_exhaustive()
  }
}

impl TestConsole {
  pub fn bind(&self, test_info: Arc<TestInfo>) {
    *self.target.lock().unwrap_or_else(PoisonError::into_inner) = Some(test_info);
  }

  pub fn unbind(&self) {
    *self.target.lock().unwrap_or_else(PoisonError::into_inner) = None;
  }
}

impl ConsoleSink for TestConsole {
  fn emit(&self, entry: &ConsoleEntry) {
    let target = self.target.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(test_info) = target.as_ref() else { return };
    // Node's split, which Playwright's reporters assume: warnings and
    // errors are stderr, everything else stdout.
    let stderr = matches!(entry.level, ConsoleLevel::Warn | ConsoleLevel::Error);
    test_info.emit_output(stderr, &entry.message);
  }
}
