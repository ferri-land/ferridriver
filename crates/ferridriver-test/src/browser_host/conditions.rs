//! The conditions of `skip`, `fixme`, `fail` and `slow` that are about a browser. The runner
//! knows those of the machine, and what `!` and `+` mean.

use crate::config::BrowserConfig;

/// Whether `condition` holds for `browser`, or `None` for one that is not known.
///
/// `#[ferritest]` refuses any other at compile time, from a list of its own (`CONDITIONS` in
/// `ferridriver-test-macros`).
pub(super) fn holds(condition: &str, browser: &BrowserConfig) -> Option<bool> {
  let used = &browser.use_options;
  Some(match condition {
    "chromium" | "chrome" => browser.browser == "chromium",
    "webkit" | "firefox" | "safari" | "ladybird" | "lightpanda" | "blood-browser" => browser.browser == condition,
    "msedge" | "chrome-beta" | "chrome-canary" => browser.channel.as_deref() == Some(condition),
    "headed" => !browser.headless,
    "headless" => browser.headless,
    "mobile" => used.is_mobile == Some(true),
    "touch" => used.has_touch == Some(true),
    // Light unless it is set otherwise.
    "dark" | "light" => used.color_scheme_fixture() == Some(condition),
    "offline" => used.offline == Some(true),
    "bypass-csp" => used.bypass_csp == Some(true),
    _ => return None,
  })
}
