//! `MouseJs`: wrapper around `ferridriver::Page::mouse()`.
//!
//! Mirrors Playwright's `page.mouse.*` namespace: `move(x, y, options?)`,
//! `click(x, y, options?)`, `dblclick(x, y, options?)`, `down(options?)`,
//! `up(options?)`, `wheel(dx, dy)`.

use ferridriver::Page;
use ferrijs::js::Opt;
use serde::Deserialize;

use crate::bindings::convert::FerriResultCtxExt;
use crate::bindings::convert::serde_from_js;

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct JsMouseClickOptions {
  button: Option<ferridriver::options::MouseButton>,
  click_count: Option<u32>,
  delay: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct JsMouseMoveOptions {
  steps: Option<u32>,
}

fn parse_click_options<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  v: Opt<ferrijs::js::Value<'js>>,
) -> ferrijs::js::Result<JsMouseClickOptions> {
  match v.0 {
    Some(val) if !val.is_undefined() && !val.is_null() => serde_from_js(ctx, val),
    _ => Ok(JsMouseClickOptions::default()),
  }
}

#[ferrijs::class(rename = "Mouse")]
pub struct MouseJs {
  page: Page,
}

impl MouseJs {
  #[must_use]
  pub fn new(page: Page) -> Self {
    Self { page }
  }
}

#[ferrijs::methods]
impl MouseJs {
  /// `mouse.click(x, y, options?: { button?, clickCount? })`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, or the core error when the page cannot
  /// dispatch the mouse events.
  #[js(rename = "click")]
  pub async fn click<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    x: f64,
    y: f64,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let o = parse_click_options(&ctx, options)?;
    let opts = ferridriver::page::MouseClickOptions {
      button: o.button,
      click_count: o.click_count,
      delay: o.delay,
    };
    call_site
      .scope(async move { self.page.mouse().click(x, y).options(opts).await.into_js_with(&ctx) })
      .await
  }

  /// `mouse.move(x, y, options?: { steps? })`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, or the core error when the page cannot
  /// dispatch the mouse events.
  #[js(rename = "move")]
  pub async fn move_<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    x: f64,
    y: f64,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let steps = match options.0 {
      Some(val) if !val.is_undefined() && !val.is_null() => serde_from_js::<JsMouseMoveOptions>(&ctx, val)?.steps,
      _ => None,
    };
    call_site
      .scope(async move {
        let mut action = self.page.mouse().move_to(x, y);
        if let Some(steps) = steps {
          action = action.steps(steps);
        }
        action.await.into_js_with(&ctx)
      })
      .await
  }

  /// `mouse.dblclick(x, y, options?: { button? })`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, or the core error when the page cannot
  /// dispatch the mouse events.
  #[js(rename = "dblclick")]
  pub async fn dblclick<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    x: f64,
    y: f64,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let o = parse_click_options(&ctx, options)?;
    let opts = ferridriver::page::MouseClickOptions {
      button: o.button,
      click_count: None,
      delay: o.delay,
    };
    call_site
      .scope(async move { self.page.mouse().dblclick(x, y).options(opts).await.into_js_with(&ctx) })
      .await
  }

  /// `mouse.down(options?: { button?, clickCount? })`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, or the core error when the page cannot
  /// dispatch the mouse events.
  #[js(rename = "down")]
  pub async fn down<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let o = parse_click_options(&ctx, options)?;
    let opts = ferridriver::page::MouseDownOptions {
      button: o.button,
      click_count: o.click_count,
    };
    call_site
      .scope(async move { self.page.mouse().down().options(opts).await.into_js_with(&ctx) })
      .await
  }

  /// `mouse.up(options?: { button?, clickCount? })`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, or the core error when the page cannot
  /// dispatch the mouse events.
  #[js(rename = "up")]
  pub async fn up<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let o = parse_click_options(&ctx, options)?;
    let opts = ferridriver::page::MouseUpOptions {
      button: o.button,
      click_count: o.click_count,
    };
    call_site
      .scope(async move { self.page.mouse().up().options(opts).await.into_js_with(&ctx) })
      .await
  }

  /// `mouse.wheel(deltaX, deltaY)`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the page cannot dispatch the wheel event.
  #[js(rename = "wheel")]
  pub async fn wheel(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
    delta_x: f64,
    delta_y: f64,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.page.mouse().wheel(delta_x, delta_y).await.into_js_with(&ctx) })
      .await
  }
}
