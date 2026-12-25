//! What a session is asked for, and what it turns out to be: the same for
//! Classic `WebDriver` and `BiDi`.
//!
//! Vendors add what they like. What nothing here reads is kept as it came.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::session::{ProxyConfiguration, UserPromptHandler, UserPromptHandlerType};

/// What a session must have, and alternatives tried in order, each merged
/// with it, for what it should have if the browser can give it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
  pub always_match: RequestedCapabilities,
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub first_match: Vec<RequestedCapabilities>,
}

impl From<RequestedCapabilities> for Capabilities {
  /// All of it required.
  fn from(always_match: RequestedCapabilities) -> Self {
    Self {
      always_match,
      first_match: Vec::new(),
    }
  }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestedCapabilities {
  #[serde(skip_serializing_if = "Option::is_none")]
  pub accept_insecure_certs: Option<bool>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub browser_name: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub platform_name: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub proxy: Option<Setting<ProxyConfiguration>>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub unhandled_prompt_behavior: Option<Setting<PromptBehavior>>,
  /// Whether `BiDi` is to be spoken beside Classic.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub web_socket_url: Option<bool>,
  /// What Safari has for [`Self::web_socket_url`].
  #[serde(rename = "safari:experimentalWebSocketUrl", skip_serializing_if = "Option::is_none")]
  pub safari_web_socket_url: Option<bool>,
  #[serde(flatten)]
  pub vendor: Vendor,
}

impl RequestedCapabilities {
  /// These, and what only `defaults` has.
  #[must_use]
  pub fn or(self, defaults: Self) -> Self {
    let mut vendor = defaults.vendor;
    vendor.0.extend(self.vendor.0);
    Self {
      accept_insecure_certs: self.accept_insecure_certs.or(defaults.accept_insecure_certs),
      browser_name: self.browser_name.or(defaults.browser_name),
      platform_name: self.platform_name.or(defaults.platform_name),
      proxy: self.proxy.or(defaults.proxy),
      unhandled_prompt_behavior: self.unhandled_prompt_behavior.or(defaults.unhandled_prompt_behavior),
      web_socket_url: self.web_socket_url.or(defaults.web_socket_url),
      safari_web_socket_url: self.safari_web_socket_url.or(defaults.safari_web_socket_url),
      vendor,
    }
  }
}

/// A capability this library sets, or passes on as a caller wrote it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Setting<T> {
  #[serde(skip_deserializing)]
  Ours(T),
  Theirs(Value),
}

/// What becomes of a dialog that no command handles.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum PromptBehavior {
  /// All that Classic drivers take.
  Every(UserPromptHandlerType),
  PerKind(UserPromptHandler),
}

/// What a session has. A driver may leave out any of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCapabilities {
  #[serde(skip_serializing_if = "Option::is_none")]
  pub accept_insecure_certs: Option<bool>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub browser_name: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub browser_version: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub platform_name: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub set_window_rect: Option<bool>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub user_agent: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub web_socket_url: Option<WebSocketUrl>,
  #[serde(
    rename = "goog:chromeOptions",
    default,
    deserialize_with = "present",
    skip_serializing_if = "Option::is_none"
  )]
  pub chrome_options: Option<ChromeOptions>,
  #[serde(flatten)]
  pub vendor: Vendor,
}

/// What is there has to be right: a `null` for options is none at all.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Option<T>, D::Error> {
  T::deserialize(deserializer).map(Some)
}

/// Where `BiDi` is spoken, or that it is not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebSocketUrl {
  At(String),
  Is(bool),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeOptions {
  /// Where Chrome listens for the `DevTools` protocol.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub debugger_address: Option<String>,
  #[serde(flatten)]
  pub others: Map<String, Value>,
}

/// Capabilities outside the standard.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Vendor(pub Map<String, Value>);

impl Vendor {
  /// One of Appium's, which has it under its prefix, bare from an old
  /// server, or among its `appium:options`.
  #[must_use]
  pub fn appium(&self, name: &str) -> Option<&Value> {
    let options = || self.0.get("appium:options")?.get(name);
    self
      .0
      .get(&format!("appium:{name}"))
      .or_else(|| self.0.get(name))
      .or_else(options)
  }

  /// What drives the device, for a session of Appium's.
  #[must_use]
  pub fn automation_name(&self) -> Option<&str> {
    self.appium("automationName")?.as_str()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn what_a_caller_asks_for_goes_before_a_default_and_is_passed_on_as_written() {
    let asked = json!({
      "browserName": "Safari",
      "proxy": { "proxyType": "manual", "ftpProxy": "127.0.0.1:21" },
      "unhandledPromptBehavior": "accept and notify",
      "bst:options": { "os": "OS X" },
    });
    let requested: RequestedCapabilities = serde_json::from_value(asked.clone()).unwrap();
    let all = requested.or(RequestedCapabilities {
      browser_name: Some("safari".into()),
      unhandled_prompt_behavior: Some(Setting::Ours(PromptBehavior::Every(UserPromptHandlerType::Ignore))),
      web_socket_url: Some(true),
      ..Default::default()
    });
    let mut expected = asked;
    expected["webSocketUrl"] = json!(true);
    assert_eq!(
      serde_json::to_value(Capabilities::from(all)).unwrap(),
      json!({ "alwaysMatch": expected })
    );
  }

  #[test]
  fn a_session_is_told_on_with_all_it_came_with() {
    let told = json!({
      "browserName": "Chrome",
      "webSocketUrl": "ws://127.0.0.1:1/session",
      "goog:chromeOptions": { "debuggerAddress": "127.0.0.1:2", "w3c": true },
      "appium:options": { "automationName": "UiAutomator2" },
    });
    let session: SessionCapabilities = serde_json::from_value(told.clone()).unwrap();
    assert_eq!(session.vendor.automation_name(), Some("UiAutomator2"));
    assert_eq!(serde_json::to_value(&session).unwrap(), told);
    assert!(serde_json::from_value::<SessionCapabilities>(json!({ "webSocketUrl": 7 })).is_err());
  }
}
