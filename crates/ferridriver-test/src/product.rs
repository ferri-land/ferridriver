//! ferridriver, as the shared runner and its reporters are to name it.

use ferridriver::FerriError;
use ferrijs_test_runner::reporter::{ErrorRef, Product, set_product};

use crate::model::TestFailure;

/// Say whose runner it is. Only the first call does anything.
pub(crate) fn install() {
  static INSTALLED: std::sync::Once = std::sync::Once::new();
  INSTALLED.call_once(|| {
    set_product(Product {
      name: "ferridriver",
      version: env!("CARGO_PKG_VERSION"),
      env: "FERRIDRIVER",
      show_trace: Some("ferridriver trace show"),
      data_dir: ".ferridriver",
      is_own_source,
      describe_error,
    });
    // One that came first has the project's own reporters as well.
    if ferrijs_test_runner::reporter::reporter_factory().is_none() {
      crate::reporter::install_reporters(None);
    }
  });
}

fn is_own_source(file: &str) -> bool {
  let parts: Vec<&str> = file.split(['/', '\\']).collect();
  parts
    .windows(2)
    .any(|pair| pair[0].starts_with("ferridriver") && pair[1] == "src")
}

/// Playwright has classes for some errors, which a script tells apart by name.
fn describe_error(error: ErrorRef<'_>) -> Option<TestFailure> {
  let error = error.downcast_ref::<FerriError>()?;
  Some(TestFailure::msg(error.display_named()))
}
