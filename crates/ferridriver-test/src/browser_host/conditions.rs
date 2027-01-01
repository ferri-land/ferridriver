//! The conditions of `skip`, `fixme`, `fail` and `slow` that are about a browser. The runner
//! knows those of the machine, and what `!` and `+` mean.

use ferridriver::Named;

use crate::config::BrowserConfig;

/// Whether `condition` holds for `browser`, or `None` for one that is not known.
///
/// `#[ferritest]` refuses any other at compile time: the browsers are the same, and the rest is in
/// `CONDITIONS` of `ferridriver-test-macros`.
pub(super) fn holds(condition: &str, browser: &BrowserConfig) -> Option<bool> {
  let used = &browser.use_options;
  Some(match condition {
    "headed" => !browser.headless,
    "headless" => browser.headless,
    "mobile" => used.is_mobile == Some(true),
    "touch" => used.has_touch == Some(true),
    // Light unless it is set otherwise.
    "dark" | "light" => used.color_scheme_fixture() == Some(condition),
    "offline" => used.offline == Some(true),
    "bypass-csp" => used.bypass_csp == Some(true),
    name => match Named::by(name)? {
      Named::Browser(product) => browser.browser == product.name(),
      Named::Channel(channel) => browser.channel.as_deref().is_some_and(|used| channel.is_called(used)),
    },
  })
}
