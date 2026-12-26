//! The model of `ferrijs-test-runner`, and the fixtures of a test that drives a browser.

use std::sync::Arc;

pub use ferrijs_test_runner::model::*;

/// The stack frame of whoever called this, where that is in the suite and not in ferridriver.
#[must_use]
#[track_caller]
pub fn caller_frame() -> Option<String> {
  crate::product::install();
  ferrijs_test_runner::model::caller_frame()
}

/// Unified fixture bag for test/step/hook callbacks.
///
/// E2E tests and hooks get browser/page/context/request/testInfo.
/// BDD steps additionally get `args/data_table/doc_string`.
/// BDD hooks get the E2E fields with BDD fields as None.
#[derive(Clone)]
pub struct TestFixtures {
  pub browser: Arc<ferridriver::Browser>,
  pub page: ferridriver::Page,
  pub context: Arc<ferridriver::context::BrowserContext>,
  pub request: Arc<ferridriver::http_client::HttpClient>,
  pub test_info: Arc<TestInfo>,
  pub modifiers: Arc<TestModifiers>,
  pub browser_config: crate::config::BrowserConfig,
  // BDD fields (None for E2E tests/hooks)
  pub bdd_args: Option<Vec<serde_json::Value>>,
  pub bdd_data_table: Option<Vec<Vec<String>>>,
  pub bdd_doc_string: Option<String>,
}
