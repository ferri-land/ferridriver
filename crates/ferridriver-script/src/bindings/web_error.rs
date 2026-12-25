//! `WebErrorJs` — `QuickJS` binding for
//! [`ferridriver::web_error::WebError`].
//!
//! Mirrors Playwright's client-side `WebError` class from
//! `packages/playwright-core/src/client/webError.ts`
//! and the public-type contract in
//! `packages/playwright-core/types/types.d.ts` —
//! `error(): Error` returning a **native JS `Error`** instance (not a
//! plain object) so `instanceof Error` holds in script-land. `page()`
//! is omitted (symmetric with `DownloadJs` / `FileChooserJs` /
//! `ConsoleMessageJs`); script-land callers have no need for the
//! page back-reference.

use ferridriver::web_error::{ErrorDetails, WebError as CoreWebError};

#[ferrijs::class(rename = "WebError")]
pub struct WebErrorJs {
  inner: CoreWebError,
}

impl WebErrorJs {
  #[must_use]
  pub fn new(inner: CoreWebError) -> Self {
    Self { inner }
  }
}

#[ferrijs::methods]
impl WebErrorJs {
  /// Playwright: `webError.error(): Error`. Returns a **native JS
  /// `Error`** instance constructed via the global `Error`
  /// constructor so `instanceof Error === true` and the value is a
  /// throwable object with a real engine-captured `stack`.
  ///
  /// # Errors
  ///
  /// Throws when the global `Error` constructor is missing or cannot build the instance.
  #[js(rename = "error")]
  pub fn error<'js>(
    &self,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine hands a method its `Ctx` by value"
    )]
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    build_native_error(&ctx, self.inner.error())
  }

  /// Playwright: `webError.location(): { url, line, column }` (0-based
  /// `line` / `column`, distinct from `ConsoleMessage.location()`'s
  /// `lineNumber` / `columnNumber`).
  ///
  /// # Errors
  ///
  /// Throws when the location object cannot be created.
  #[js(rename = "location")]
  pub fn location<'js>(&self, ctx: ferrijs::js::Ctx<'js>) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    let loc = self.inner.location();
    let obj = ferrijs::js::Object::new(ctx)?;
    obj.set("url", loc.url.clone())?;
    obj.set("line", loc.line_number)?;
    obj.set("column", loc.column_number)?;
    Ok(obj.into_value())
  }
}

/// Shared helper: construct a native JS `Error` from an [`ErrorDetails`]
/// snapshot. Reused by `WebErrorJs::error` (context-scoped) AND by
/// `PageJs::waitForEvent('pageerror')` (page-scoped, Playwright-parity
/// `Promise<Error>`).
///
/// Constructs the `Error` natively via the global `Error` constructor
/// (`ferrijs::js::Constructor::construct`, the same call-as-new
/// path `page.route` uses for `new URL(...)`), then sets `name` and a
/// non-empty `stack` on the instance. No `ctx.eval` of a JS factory.
///
/// # Errors
///
/// When the global `Error` constructor is missing or cannot build the instance.
pub fn build_native_error<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  details: &ErrorDetails,
) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
  let err_ctor: ferrijs::js::Constructor<'js> = ctx.globals().get("Error")?;
  let err: ferrijs::js::Object<'js> = err_ctor.construct((details.message.clone(),))?;
  err.set("name", details.name.clone())?;
  if !details.stack.is_empty() {
    err.set("stack", details.stack.clone())?;
  }
  Ok(err.into_value())
}
