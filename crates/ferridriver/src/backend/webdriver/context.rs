use ferridriver_product::Feature;
use ferridriver_webdriver_proto::document::NO_ARGUMENTS;
use ferridriver_webdriver_proto::window::SetWindowRect;

use super::page::WebDriverPage;
use crate::error::Result;
use crate::options::{BrowserContextOptions, ViewportConfig, ViewportOption};

impl WebDriverPage {
  /// # Errors
  ///
  /// Returns `FerriError::Unsupported` for an `ignore_https_errors` that differs from the negotiated
  /// `acceptInsecureCerts`. Otherwise forwards the error from `emulate_viewport`.
  pub async fn apply_context_options(&self, opts: &BrowserContextOptions) -> Result<()> {
    if let Some(ignore) = opts.ignore_https_errors
      && self.capabilities.accept_insecure_certs != Some(ignore)
    {
      return Err(self.shared.session.refused_this(
        Feature::LiveContext,
        "a WebDriver session takes or refuses such certificates from its start",
        Some("pass acceptInsecureCerts in the capabilities it is made with"),
      ));
    }
    // The size that every page gets unless told otherwise asks nothing of a screen that keeps its own.
    let keeps_its_size = !self.shared.session.features().has(Feature::Viewport);
    if let Some(viewport) = opts.resolved_viewport()
      && !(keeps_its_size && matches!(opts.viewport, ViewportOption::Default))
    {
      self.emulate_viewport(&viewport).await?;
    }
    Ok(())
  }

  /// The size of the page area, which is all there is to a viewport here.
  pub(crate) async fn viewport_config(&self) -> Result<ViewportConfig> {
    let page: PageArea = self
      .ask("return {width:innerWidth,height:innerHeight};", NO_ARGUMENTS)
      .await?;
    Ok(ViewportConfig {
      width: page.width,
      height: page.height,
      ..ViewportConfig::default()
    })
  }

  /// # Errors
  ///
  /// Returns an error when reading the window chrome size or the `WebDriver`
  /// `POST /session/{id}/window/rect` command fails.
  pub async fn emulate_viewport(&self, viewport: &ViewportConfig) -> Result<()> {
    let chrome: Chrome = self
      .ask(
        "return {width:outerWidth-innerWidth,height:outerHeight-innerHeight};",
        NO_ARGUMENTS,
      )
      .await?;
    self
      .send(&SetWindowRect {
        width: viewport.width + chrome.width,
        height: viewport.height + chrome.height,
      })
      .await
      .map(|_| ())
  }
}

#[derive(serde::Deserialize)]
struct PageArea {
  width: i64,
  height: i64,
}

/// What a window has around its page.
#[derive(serde::Deserialize)]
struct Chrome {
  width: i64,
  height: i64,
}
