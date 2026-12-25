//! `KeyboardJs`: wrapper around `ferridriver::Page::keyboard()`.
//!
//! Mirrors Playwright's `page.keyboard.*` namespace: `down(key)`,
//! `up(key)`, `press(key)` without a selector (acts on whatever element
//! currently has focus).

use ferridriver::Page;

use ferrijs::js::Opt;
use serde::Deserialize;

use crate::bindings::convert::FerriResultCtxExt;
use crate::bindings::convert::serde_from_js;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct JsKeyDelay {
  delay: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct JsKeyType {
  delay: Option<u64>,
  named_keys: Option<bool>,
}

fn parse_delay<'js>(ctx: &ferrijs::js::Ctx<'js>, v: Opt<ferrijs::js::Value<'js>>) -> ferrijs::js::Result<Option<u64>> {
  match v.0 {
    Some(val) if !val.is_undefined() && !val.is_null() => Ok(serde_from_js::<JsKeyDelay>(ctx, val)?.delay),
    _ => Ok(None),
  }
}

fn parse_type_options<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  v: Opt<ferrijs::js::Value<'js>>,
) -> ferrijs::js::Result<Option<ferridriver::page::KeyboardTypeOptions>> {
  match v.0 {
    Some(val) if !val.is_undefined() && !val.is_null() => {
      let parsed = serde_from_js::<JsKeyType>(ctx, val)?;
      Ok(Some(ferridriver::page::KeyboardTypeOptions {
        delay: parsed.delay,
        named_keys: parsed.named_keys,
      }))
    },
    _ => Ok(None),
  }
}

#[ferrijs::class(rename = "Keyboard")]
pub struct KeyboardJs {
  page: Page,
}

impl KeyboardJs {
  #[must_use]
  pub fn new(page: Page) -> Self {
    Self { page }
  }
}

#[ferrijs::methods]
impl KeyboardJs {
  /// Dispatch a `keydown` event for `key` on the currently focused element.
  ///
  /// # Errors
  ///
  /// Rejects with the core error for an unknown key or a page that is closed.
  #[js(rename = "down")]
  pub async fn down(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
    key: String,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.page.keyboard().down(&key).await.into_js_with(&ctx) })
      .await
  }

  /// Dispatch a `keyup` event for `key` on the currently focused element.
  ///
  /// # Errors
  ///
  /// Rejects with the core error for an unknown key or a page that is closed.
  #[js(rename = "up")]
  pub async fn up(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
    key: String,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.page.keyboard().up(&key).await.into_js_with(&ctx) })
      .await
  }

  /// `keyboard.press(key, options?: { delay? })`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, or the core error for an unknown key or a
  /// page that is closed.
  #[js(rename = "press")]
  pub async fn press<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    key: String,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let delay = parse_delay(&ctx, options)?;
    let opts = delay.map(|d| ferridriver::page::KeyboardPressOptions { delay: Some(d) });
    call_site
      .scope(async move {
        self
          .page
          .keyboard()
          .press(&key)
          .maybe_options(opts)
          .await
          .into_js_with(&ctx)
      })
      .await
  }

  /// `keyboard.type(text, options?: { delay?, namedKeys? })`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, or the core error when typing fails.
  #[js(rename = "type")]
  pub async fn type_<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    text: String,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let opts = parse_type_options(&ctx, options)?;
    call_site
      .scope(async move {
        self
          .page
          .keyboard()
          .type_text(&text)
          .maybe_options(opts)
          .await
          .into_js_with(&ctx)
      })
      .await
  }

  /// `keyboard.insertText(text)` — `input` event only, no key events.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the text cannot be inserted.
  #[js(rename = "insertText")]
  pub async fn insert_text(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
    text: String,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.page.keyboard().insert_text(&text).await.into_js_with(&ctx) })
      .await
  }
}
