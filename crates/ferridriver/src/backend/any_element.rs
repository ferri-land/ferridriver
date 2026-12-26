//! `AnyElement` — zero-cost enum dispatch across all browser backends.

use crate::error::Result;

use super::cdp;
#[cfg(feature = "firefox")]
use super::juggler;
#[cfg(feature = "webkit")]
use super::webkit;
#[cfg(feature = "webdriver")]
use super::{bidi, webdriver};

/// Element handle — enum dispatch across backends.
pub enum AnyElement {
  Cdp(cdp::CdpElement),
  #[cfg(feature = "webkit")]
  WebKit(webkit::WebKitElement),
  #[cfg(feature = "firefox")]
  Juggler(juggler::JugglerElement),
  #[cfg(feature = "webdriver")]
  Bidi(bidi::BidiElement),
  #[cfg(feature = "webdriver")]
  WebDriver(webdriver::element::WebDriverElement),
}

macro_rules! element_dispatch {
  ($self:expr, $method:ident ( $($arg:expr),* $(,)? )) => {
    match $self {
      AnyElement::Cdp(e) => e.$method($($arg),*).await,
      #[cfg(feature = "webkit")]
      AnyElement::WebKit(e) => e.$method($($arg),*).await,
      #[cfg(feature = "firefox")]
      AnyElement::Juggler(e) => e.$method($($arg),*).await,
      #[cfg(feature = "webdriver")]
      AnyElement::Bidi(e) => e.$method($($arg),*).await,
      #[cfg(feature = "webdriver")]
      AnyElement::WebDriver(e) => e.$method($($arg),*).await,
    }
  };
}

impl AnyElement {
  /// # Errors
  ///
  /// Forwards the error of the active backend's `call_js_fn`.
  pub async fn call_js_fn(&self, function: &str) -> Result<()> {
    element_dispatch!(self, call_js_fn(function))
  }

  /// # Errors
  ///
  /// Forwards the error of the active backend's `call_js_fn_value`.
  pub async fn call_js_fn_value(&self, function: &str) -> Result<Option<serde_json::Value>> {
    element_dispatch!(self, call_js_fn_value(function))
  }

  /// # Errors
  ///
  /// Forwards the error of the active backend, and fails for an element that
  /// has no box or no document, which may still come.
  pub async fn scroll_into_view(&self) -> Result<()> {
    use crate::error::FerriError;
    let refused = match self {
      Self::Cdp(element) => match element.scroll_into_view().await {
        Err(FerriError::Protocol { message, .. }) if message.contains("does not have a layout object") => {
          Some("error:notvisible".to_owned())
        },
        Err(FerriError::Protocol { message, .. }) if message.contains("is detached from document") => {
          Some("error:notconnected".to_owned())
        },
        scrolled => return scrolled,
      },
      #[cfg(any(feature = "firefox", feature = "webkit", feature = "webdriver"))]
      _ => {
        let answer = self.call_js_fn_value(super::SCROLL_INTO_VIEW_IF_NEEDED).await?;
        answer.and_then(|answer| answer.as_str().map(ToOwned::to_owned))
      },
    };
    refused.map_or(Ok(()), |refused| Err(FerriError::not_actionable(refused)))
  }
}
