use ferridriver_webdriver_proto::capabilities::{
  Capabilities, PromptBehavior, RequestedCapabilities, SessionCapabilities, Setting,
};
use serde_json::Value;

use super::page::WebDriverPage;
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

/// Whether this is Safari on a Mac, rather than on a device.
pub(crate) fn is_desktop_safari(capabilities: &SessionCapabilities) -> bool {
  named(capabilities.browser_name.as_deref(), "safari") && !uses_xcuitest(capabilities)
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

impl WebDriverPage {
  pub(crate) fn supports_window_resize(&self) -> bool {
    self.capabilities.set_window_rect != Some(false) && !uses_xcuitest(&self.capabilities)
  }
}

macro_rules! unavailable {
  ($name:ident($($arg:ident: $ty:ty),* $(,)?) -> $output:ty, $reason:literal) => {
    pub fn $name(&self, $($arg: $ty),*) -> impl std::future::Future<Output = Result<$output>> + Send {
      std::future::ready(Err(FerriError::unsupported($reason)))
    }
  };
}

impl WebDriverPage {
  unavailable!(request_gc() -> (), "Classic WebDriver does not expose JavaScript garbage collection");
  unavailable!(
    emulate_media(_options: &crate::options::EmulateMediaOptions) -> (),
    "Classic WebDriver does not expose media emulation"
  );
  unavailable!(
    set_extra_http_headers(_headers: &rustc_hash::FxHashMap<String, String>) -> (),
    "Classic WebDriver does not expose request header overrides"
  );
  unavailable!(
    set_http_credentials(_credentials: Option<Vec<crate::options::HttpCredentials>>) -> (),
    "Classic WebDriver does not expose HTTP authentication interception"
  );
  unavailable!(
    set_geolocation(_position: Option<crate::options::Geolocation>) -> (),
    "Classic WebDriver does not expose geolocation emulation"
  );
  unavailable!(reset_permissions() -> (), "Classic WebDriver does not expose browser permission overrides");
  unavailable!(
    start_tracing(_categories: Option<&[String]>) -> (),
    "Classic WebDriver does not expose engine tracing"
  );
  unavailable!(stop_tracing() -> Vec<serde_json::Value>, "Classic WebDriver does not expose engine tracing");
  unavailable!(metrics() -> Vec<crate::backend::MetricData>, "Classic WebDriver does not expose engine performance metrics");
  unavailable!(
    route(_route: crate::route::RegisteredRoute) -> (),
    "Classic WebDriver does not expose network interception"
  );
  unavailable!(
    unroute(
      _matcher: &crate::url_matcher::UrlMatcher,
      _scope: crate::route::RouteScope,
      _handler_id: Option<usize>,
    ) -> (),
    "Classic WebDriver does not expose network interception"
  );
  unavailable!(
    unroute_all(_behavior: crate::options::UnrouteBehavior, _scope: Option<crate::route::RouteScope>) -> (),
    "Classic WebDriver does not expose network interception"
  );
  unavailable!(
    expose_binding(_name: &str, _binding: crate::backend::PageBinding) -> (),
    "Classic WebDriver does not expose browser-to-host script channels"
  );
  unavailable!(
    remove_exposed_function(_name: &str) -> (),
    "Classic WebDriver does not expose browser-to-host script channels"
  );
  unavailable!(
    expose_callback(_name: &str, _binding: crate::backend::PageBinding) -> (),
    "Classic WebDriver does not expose browser-to-host script channels"
  );
  unavailable!(
    add_init_script(_source: &str) -> String,
    "Classic WebDriver cannot register scripts before document execution"
  );
  unavailable!(
    remove_init_script(_identifier: &str) -> (),
    "Classic WebDriver cannot register scripts before document execution"
  );
  unavailable!(stop_screencast() -> (), "Classic WebDriver does not expose a screencast stream");
}
