use std::sync::Arc;

use ferridriver_webdriver_proto::capabilities::{RequestedCapabilities, WebSocketUrl};
use serde_json::Value;

use super::browser::WebDriverBrowser;
use super::capabilities;
use super::session::WebDriverSession;
use crate::backend::{AnyBrowser, WebDriverProtocol, bidi::BidiBrowser};
use crate::error::{FerriError, Result};

impl WebDriverProtocol {
  fn resolve(self, asked: &RequestedCapabilities) -> Result<Self> {
    let requested = match asked.web_socket_url {
      None => return Ok(self),
      Some(true) => Self::Bidi,
      Some(false) => Self::Classic,
    };
    if self != Self::Auto && self != requested {
      return Err(FerriError::invalid_argument(
        "webSocketUrl",
        "conflicts with the selected WebDriver protocol",
      ));
    }
    Ok(requested)
  }
}

pub(crate) async fn connect(
  endpoint: &str,
  browser_name: &str,
  capabilities: Option<&Value>,
  headers: Option<&rustc_hash::FxHashMap<String, String>>,
  timeout_ms: Option<u64>,
  protocol: WebDriverProtocol,
) -> Result<AnyBrowser> {
  let asked = capabilities::asked(capabilities)?;
  let protocol = protocol.resolve(&asked)?;
  let effective_name = asked.browser_name.as_deref().unwrap_or(browser_name);
  if protocol != WebDriverProtocol::Bidi
    && effective_name.eq_ignore_ascii_case("chrome")
    && capabilities::is_appium_chrome(&asked)
  {
    return Box::pin(super::connect_android_chrome(
      endpoint, asked, headers, timeout_ms, protocol,
    ))
    .await;
  }
  let timeout_ms = timeout_ms.unwrap_or(30_000);
  let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
  let request_bidi = protocol == WebDriverProtocol::Bidi
    || (protocol == WebDriverProtocol::Auto && !effective_name.eq_ignore_ascii_case("safari"));
  let requested = if request_bidi {
    capabilities::speaking_bidi(asked, browser_name)
  } else {
    capabilities::classic(asked, browser_name).into()
  };
  let created = Box::pin(WebDriverSession::create(
    super::http_client(headers)?,
    super::session_url(endpoint)?,
    requested,
    timeout_ms,
    headers,
  ))
  .await?;
  let owner = Arc::clone(&created.session);
  let attach = async {
    match &created.capabilities.web_socket_url {
      Some(WebSocketUrl::At(url)) if !url.is_empty() && protocol != WebDriverProtocol::Classic => {
        BidiBrowser::from_created(created, endpoint, headers)
          .await
          .map(AnyBrowser::Bidi)
      },
      None | Some(WebSocketUrl::Is(false)) if protocol != WebDriverProtocol::Bidi => {
        WebDriverBrowser::from_created(created, deadline, timeout_ms)
          .await
          .map(AnyBrowser::WebDriver)
      },
      Some(_) if protocol == WebDriverProtocol::Classic => {
        WebDriverBrowser::from_created(created, deadline, timeout_ms)
          .await
          .map(AnyBrowser::WebDriver)
      },
      None | Some(WebSocketUrl::Is(false)) => Err(FerriError::unavailable(
        "WebDriver server created a Classic session without a BiDi webSocketUrl capability",
      )),
      Some(_) => Err(FerriError::protocol(
        "WebDriver capabilities",
        "webSocketUrl must be a non-empty WebSocket URL",
      )),
    }
  };
  let result = if timeout_ms == 0 {
    attach.await
  } else {
    tokio::time::timeout_at(deadline, attach)
      .await
      .unwrap_or_else(|_| Err(FerriError::timeout("connecting WebDriver session", timeout_ms)))
  };
  match result {
    Ok(browser) => Ok(browser),
    Err(error) => {
      if let Err(cleanup) = owner.close().await {
        return Err(FerriError::backend(format!("{error}; cleanup failed: {cleanup}")));
      }
      Err(error)
    },
  }
}
