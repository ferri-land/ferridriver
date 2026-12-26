//! `ConsoleMessageJs` — `QuickJS` binding for
//! [`ferridriver::console_message::ConsoleMessage`].
//!
//! Mirrors Playwright's client-side `ConsoleMessage` class from
//! `packages/playwright-core/src/client/consoleMessage.ts`:
//! sync `type()` / `text()` / `args()` / `location()` / `timestamp()` /
//! `page()`.

use ferridriver::console_message::ConsoleMessage as CoreConsoleMessage;
use ferrijs::js::Class;

use crate::bindings::js_handle::HandleJs;

#[ferrijs::class(rename = "ConsoleMessage")]
pub struct ConsoleMessageJs {
  inner: CoreConsoleMessage,
}

impl ConsoleMessageJs {
  #[must_use]
  pub fn new(inner: CoreConsoleMessage) -> Self {
    Self { inner }
  }
}

#[ferrijs::methods]
impl ConsoleMessageJs {
  /// Playwright: `consoleMessage.type(): string`.
  #[js(rename = "type")]
  #[must_use]
  pub fn type_str(&self) -> String {
    self.inner.type_str().to_string()
  }

  /// Playwright: `consoleMessage.text(): string`.
  #[js(rename = "text")]
  #[must_use]
  pub fn text(&self) -> String {
    self.inner.text().to_string()
  }

  /// Playwright: `consoleMessage.args(): JSHandle[]`.
  ///
  /// # Errors
  ///
  /// Throws when a `JSHandle` object cannot be created in this context.
  #[js(rename = "args")]
  pub fn args<'js>(
    &self,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine hands a method its `Ctx` by value"
    )]
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<Vec<ferrijs::js::Value<'js>>> {
    let args = self.inner.args();
    let mut out = Vec::with_capacity(args.len());
    for h in args {
      out.push(ferrijs::js::IntoJs::into_js(HandleJs(h), &ctx)?);
    }
    Ok(out)
  }

  /// Playwright: `consoleMessage.location(): { url, lineNumber, columnNumber }`.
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
    obj.set("lineNumber", loc.line_number)?;
    obj.set("columnNumber", loc.column_number)?;
    Ok(obj.into_value())
  }

  /// Playwright: `consoleMessage.worker(): Worker | null`.
  ///
  /// # Errors
  ///
  /// Throws when the worker's object cannot be created in this context.
  #[js(rename = "worker")]
  pub fn worker<'js>(
    &self,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine hands a method its `Ctx` by value"
    )]
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<crate::bindings::convert::Null<Class<'js, crate::bindings::worker::WorkerJs>>> {
    self
      .inner
      .worker()
      .map(|worker| crate::bindings::identity::worker_object(&ctx, worker.clone()))
      .transpose()
      .map(crate::bindings::convert::Null)
  }

  /// Playwright: `consoleMessage.page(): Page | null`.
  ///
  /// # Errors
  ///
  /// Throws when the page's object cannot be created or restored in this context.
  #[js(rename = "page")]
  pub fn page<'js>(
    &self,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine hands a method its `Ctx` by value"
    )]
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<crate::bindings::convert::Null<Class<'js, crate::bindings::page::PageJs>>> {
    self
      .inner
      .page()
      .map(|page| crate::bindings::identity::page_object(&ctx, page))
      .transpose()
      .map(crate::bindings::convert::Null)
  }

  /// Playwright: `consoleMessage.timestamp(): number`.
  #[js(rename = "timestamp")]
  #[must_use]
  pub fn timestamp(&self) -> f64 {
    crate::bindings::convert::u64_to_f64(self.inner.timestamp())
  }
}
