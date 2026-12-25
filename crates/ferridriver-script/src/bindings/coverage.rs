//! `CoverageJs`: Playwright's `page.coverage` (`client/coverage.ts`).
//! Chromium only.

use ferrijs::js::{Ctx, Opt, Value};

use crate::bindings::convert::{FerriResultCtxExt, serde_from_js, serde_to_js};

#[ferrijs::class(rename = "Coverage")]
pub struct CoverageJs {
  inner: ferridriver::coverage::Coverage,
}

impl CoverageJs {
  #[must_use]
  pub(crate) fn new(inner: ferridriver::coverage::Coverage) -> Self {
    Self { inner }
  }
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct JsCoverageOptions {
  reset_on_navigation: Option<bool>,
  report_anonymous_scripts: Option<bool>,
}

fn options<'js>(ctx: &Ctx<'js>, options: Opt<Value<'js>>) -> ferrijs::js::Result<JsCoverageOptions> {
  match options.0 {
    Some(value) if !value.is_undefined() && !value.is_null() => serde_from_js(ctx, value),
    _ => Ok(JsCoverageOptions::default()),
  }
}

#[ferrijs::methods]
impl CoverageJs {
  /// Playwright: `coverage.startJSCoverage(options?)`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, or the core error when coverage is already
  /// running, the browser is not Chromium, or the protocol fails.
  #[js(rename = "startJSCoverage")]
  pub async fn start_js_coverage<'js>(&self, ctx: Ctx<'js>, options_bag: Opt<Value<'js>>) -> ferrijs::js::Result<()> {
    let options = options(&ctx, options_bag)?;
    self
      .inner
      .start_js_coverage()
      .options(ferridriver::coverage::JsCoverageOptions {
        reset_on_navigation: options.reset_on_navigation,
        report_anonymous_scripts: options.report_anonymous_scripts,
      })
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `coverage.stopJSCoverage(): Promise<JSCoverageEntry[]>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the protocol fails while collecting.
  #[js(rename = "stopJSCoverage")]
  pub async fn stop_js_coverage<'js>(&self, ctx: Ctx<'js>) -> ferrijs::js::Result<Value<'js>> {
    let entries = self.inner.stop_js_coverage().await.into_js_with(&ctx)?;
    serde_to_js(&ctx, &entries)
  }

  /// Playwright: `coverage.startCSSCoverage(options?)`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, or the core error when coverage is already
  /// running, the browser is not Chromium, or the protocol fails.
  #[js(rename = "startCSSCoverage")]
  pub async fn start_css_coverage<'js>(&self, ctx: Ctx<'js>, options_bag: Opt<Value<'js>>) -> ferrijs::js::Result<()> {
    let options = options(&ctx, options_bag)?;
    self
      .inner
      .start_css_coverage()
      .options(ferridriver::coverage::CssCoverageOptions {
        reset_on_navigation: options.reset_on_navigation,
      })
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `coverage.stopCSSCoverage(): Promise<CSSCoverageEntry[]>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the protocol fails while collecting.
  #[js(rename = "stopCSSCoverage")]
  pub async fn stop_css_coverage<'js>(&self, ctx: Ctx<'js>) -> ferrijs::js::Result<Value<'js>> {
    let entries = self.inner.stop_css_coverage().await.into_js_with(&ctx)?;
    serde_to_js(&ctx, &entries)
  }
}
