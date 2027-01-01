use ferridriver_product::{Deviations, Lack, known, lacks};
use ferridriver_webdriver_proto::capabilities::{
  Capabilities, PromptBehavior, RequestedCapabilities, SessionCapabilities, Setting,
};
use serde_json::Value;

use crate::error::{FerriError, Result};

/// What a caller asks of a session.
///
/// # Errors
///
/// `FerriError::InvalidArgument` for what is no object, or has another type
/// than the standard gives it.
pub(crate) fn asked(capabilities: Option<&Value>) -> Result<RequestedCapabilities> {
  match capabilities {
    None => Ok(RequestedCapabilities::default()),
    Some(Value::Object(capabilities)) => serde_json::from_value(Value::Object(capabilities.clone()))
      .map_err(|error| FerriError::invalid_argument("capabilities", error.to_string())),
    Some(_) => Err(FerriError::invalid_argument("capabilities", "expected an object")),
  }
}

/// `asked` of a Classic session with `browser_name`.
pub(crate) fn classic(asked: RequestedCapabilities, browser_name: &str) -> RequestedCapabilities {
  let ignored = PromptBehavior::Every(ferridriver_bidi_proto::session::UserPromptHandlerType::Ignore);
  asked.or(RequestedCapabilities {
    browser_name: Some(browser_name.to_owned()),
    unhandled_prompt_behavior: Some(Setting::Ours(ignored)),
    ..Default::default()
  })
}

/// `asked` of a session that speaks `BiDi` too. The browser is driven through
/// it, so a caller cannot turn it off. Certificates nobody vouches for are
/// taken where the browser can, unless the caller decided either way: one
/// that cannot refuses a session that requires it. Not in Chrome, which then
/// has no context that refuses them.
pub(crate) fn speaking_bidi(asked: RequestedCapabilities, browser_name: &str) -> Capabilities {
  let mut always_match = classic(asked, browser_name);
  always_match.web_socket_url = Some(true);
  if named(always_match.browser_name.as_deref(), "safari") {
    always_match.safari_web_socket_url.get_or_insert(true);
  }
  let first_match = match always_match.accept_insecure_certs {
    None if !is_chromium(always_match.browser_name.as_deref()) => vec![
      RequestedCapabilities {
        accept_insecure_certs: Some(true),
        ..Default::default()
      },
      RequestedCapabilities::default(),
    ],
    _ => Vec::new(),
  };
  Capabilities {
    always_match,
    first_match,
  }
}

/// Whether a session of the browser called `name` is one of Chromium's.
pub(crate) fn is_chromium(name: Option<&str>) -> bool {
  ["chrome", "chrome-headless-shell", "chromium", "msedge", "microsoftedge"]
    .iter()
    .any(|chromium| named(name, chromium))
}

/// Whether what a browser, a system or a driver is called is `name`.
pub(crate) fn named(told: Option<&str>, name: &str) -> bool {
  told.is_some_and(|told| told.eq_ignore_ascii_case(name))
}

/// Whether Chrome on an Android device is asked for, rather than an app.
pub(crate) fn is_appium_chrome(asked: &RequestedCapabilities) -> bool {
  let vendor = &asked.vendor;
  let app = ["app", "appPackage", "bundleId"];
  !app.iter().any(|name| vendor.appium(name).is_some())
    && named(asked.platform_name.as_deref(), "android")
    && named(vendor.automation_name(), "uiautomator2")
    && asked
      .browser_name
      .as_deref()
      .is_none_or(|name| named(Some(name), "chrome"))
}

pub(crate) fn uses_xcuitest(capabilities: &SessionCapabilities) -> bool {
  named(capabilities.platform_name.as_deref(), "ios") && named(capabilities.vendor.automation_name(), "xcuitest")
}

/// How the browser of a Classic session differs by where it runs.
pub(crate) fn deviations(capabilities: &SessionCapabilities) -> Deviations {
  if uses_xcuitest(capabilities) {
    known::SAFARI_ON_A_DEVICE
  } else if named(capabilities.browser_name.as_deref(), "safari") {
    known::SAFARI_ON_A_DESK
  } else {
    Deviations::NONE
  }
}

/// What a Classic session told of itself at the start that its browser cannot do elsewhere.
pub(crate) fn lacks(capabilities: &SessionCapabilities) -> &'static [Lack] {
  if uses_xcuitest(capabilities) {
    lacks::SAFARI_ON_A_DEVICE
  } else if capabilities.set_window_rect == Some(false) {
    lacks::FIXED_WINDOW
  } else {
    &[]
  }
}
