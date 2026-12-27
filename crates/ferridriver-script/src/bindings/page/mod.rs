//! `PageJs`: JS wrapper around `ferridriver::Page`.
//!
//! Methods mirror `ferridriver::Page`'s public surface one-for-one; each is a
//! small delegation that converts `FerriError` into `ferrijs::js::Error` at the
//! boundary via [`super::convert::FerriResultCtxExt`].

mod annotate;
pub(crate) mod callbacks;
pub(crate) mod capture;
mod events;
pub(crate) mod options;
mod profiler;
pub(crate) mod routing;
mod screencast;
mod waits;

pub(crate) use callbacks::*;
pub(crate) use events::*;
pub(crate) use options::*;
pub use profiler::TouchscreenJs;
pub(crate) use waits::WaitOptions;

use std::sync::Arc;

use ferridriver::Page;
use ferrijs::js::{Class, Opt, This};

use crate::bindings::convert::FerriResultCtxExt;
use crate::bindings::convert::init_script_from_js;
use crate::bindings::convert::throw_named;
use crate::bindings::keyboard::KeyboardJs;
use crate::bindings::locator::LocatorJs;
use crate::bindings::mouse::MouseJs;

/// JS-visible wrapper around [`ferridriver::Page`].
///
/// Held as `Page` so the same page can be shared with the MCP session
/// while the script runs; dropping the wrapper does not close the page.
#[ferrijs::class(rename = "Page")]
pub struct PageJs {
  inner: Page,
  /// VM-loop handle used by `page.route` to dispatch JS callbacks
  /// from a separate tokio task back into the script's JS context.
  /// `None` only when the wrapper was constructed directly (e.g. by
  /// tests); the engine always installs `PageJs` via
  /// `install_page` which sets this field.
  vm: Option<ferrijs::VmHandle>,
  /// Maps a handler locator's selector to the persisted-callback ids so
  /// `removeLocatorHandler` can drop them. (`QuickJS` `addLocatorHandler`
  /// itself is Unsupported -- see its binding -- so this normally stays empty.)
  locator_handler_ids: Arc<std::sync::Mutex<rustc_hash::FxHashMap<String, Vec<u64>>>>,
  coverage_session: Arc<tokio::sync::Mutex<Option<ferridriver::CdpSession>>>,
}

impl PageJs {
  #[must_use]
  pub fn new(inner: Page) -> Self {
    Self {
      inner,
      vm: None,
      locator_handler_ids: Arc::new(std::sync::Mutex::new(rustc_hash::FxHashMap::default())),
      coverage_session: Arc::new(tokio::sync::Mutex::new(None)),
    }
  }

  #[must_use]
  pub fn new_with_vm(inner: Page, vm: ferrijs::VmHandle) -> Self {
    Self {
      inner,
      vm: Some(vm),
      locator_handler_ids: Arc::new(std::sync::Mutex::new(rustc_hash::FxHashMap::default())),
      coverage_session: Arc::new(tokio::sync::Mutex::new(None)),
    }
  }

  /// This page's route-registry owner key.
  fn route_owner(&self) -> RouteOwner {
    RouteOwner::Page(self.inner.backend_page_id())
  }

  fn response_object(&self, response: ferridriver::network::Response) -> crate::bindings::identity::ResponseObject {
    crate::bindings::identity::ResponseObject {
      response,
      page: Some(self.inner.clone()),
    }
  }

  /// What a navigation answers, once the page's listeners were called for all
  /// that led there.
  async fn arrived(
    &self,
    ctx: &ferrijs::js::Ctx<'_>,
    navigated: ferridriver::Result<Option<ferridriver::network::Response>>,
  ) -> ferrijs::js::Result<Option<crate::bindings::identity::ResponseObject>> {
    crate::bindings::listeners::drain(ctx).await;
    let response = navigated.into_js_with(ctx)?;
    Ok(response.map(|response| self.response_object(response)))
  }

  fn backend_page_id(&self) -> usize {
    self.inner.backend_page_id()
  }

  /// Clone of the wrapped `Page` for cross-binding consumers
  /// (used by `expect()` to lift a `PageJs` into an assertion target).
  #[must_use]
  pub fn page_arc(&self) -> Page {
    self.inner.clone()
  }

  #[must_use]
  pub fn page(&self) -> &Page {
    &self.inner
  }
}

/// Build a `PageJs` for a page minted from script (`newPage`,
/// `locator.page()`, `frame.page()`), threading the session's VM-loop
/// handle (stashed as userdata at `Session::create`) so `page.route` /
/// `page.exposeFunction` cross-task dispatch works on script-launched
/// browsers — not just the MCP-prebound page.
pub(crate) fn pagejs_for_ctx(ctx: &ferrijs::js::Ctx<'_>, page: Page) -> PageJs {
  match ferrijs::vm_handle(ctx) {
    Some(vm) => PageJs::new_with_vm(page, vm),
    None => PageJs::new(page),
  }
}

crate::bindings::macros::qjs_impl! {
  impl PageJs {
    @mixin locator_queries(optional_frame_locator);
    @mixin selector_surface();
    @mixin event_emitter();
  // ── Navigation ────────────────────────────────────────────────────────────

  /// Navigate to `url`. Accepts `{ waitUntil?, timeout?, referer? }` to
  /// mirror Playwright's `page.goto(url, options?)`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the navigation fails.
  #[js(rename = "goto")]
  pub async fn goto<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    url: String,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<crate::bindings::convert::Null<crate::bindings::identity::ResponseObject>> {
    call_site
      .scope(async move {
        let opts = parse_goto_options(&ctx, options)?;
        crate::bindings::convert::navigable(&ctx, &self.inner.resolve_with_base_url(&url).await)?;
        let resp = self.inner.goto(&url).maybe_options(opts).await;
        self.arrived(&ctx, resp).await
      })
      .await
      .map(crate::bindings::convert::Null)
  }

  /// Reload the current page. Accepts the same option bag as `goto`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the reload fails.
  #[js(rename = "reload")]
  pub async fn reload<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<crate::bindings::convert::Null<crate::bindings::identity::ResponseObject>> {
    call_site
      .scope(async move {
        let opts = parse_goto_options(&ctx, options)?;
        let resp = self.inner.reload().maybe_options(opts.map(Into::into)).await;
        self.arrived(&ctx, resp).await
      })
      .await
      .map(crate::bindings::convert::Null)
  }

  /// Navigate back in history. Accepts the same option bag as `goto`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the navigation fails.
  #[js(rename = "goBack")]
  pub async fn go_back<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<crate::bindings::convert::Null<crate::bindings::identity::ResponseObject>> {
    call_site
      .scope(async move {
        let opts = parse_goto_options(&ctx, options)?;
        let resp = self.inner.go_back().maybe_options(opts.map(Into::into)).await;
        self.arrived(&ctx, resp).await
      })
      .await
      .map(crate::bindings::convert::Null)
  }

  /// Navigate forward in history. Accepts the same option bag as `goto`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the navigation fails.
  #[js(rename = "goForward")]
  pub async fn go_forward<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<crate::bindings::convert::Null<crate::bindings::identity::ResponseObject>> {
    call_site
      .scope(async move {
        let opts = parse_goto_options(&ctx, options)?;
        let resp = self.inner.go_forward().maybe_options(opts.map(Into::into)).await;
        self.arrived(&ctx, resp).await
      })
      .await
      .map(crate::bindings::convert::Null)
  }

  /// Current URL of the page.
  /// Playwright: `page.url(): string` — synchronous.
  #[js(rename = "url")]
  #[must_use]
  pub fn url(&self) -> String {
    self.inner.url()
  }

  /// Playwright: `page.video(): null | Video` —
  /// `packages/playwright-core/types/types.d.ts`.
  /// Returns a live `Video` handle when the owning context was
  /// created with `recordVideo`, or `null` otherwise.
  ///
  /// # Errors
  ///
  /// Throws when the `Video` instance cannot be created in this context.
  #[js(rename = "video")]
  pub fn video<'js>(&self, ctx: ferrijs::js::Ctx<'js>) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    use ferrijs::js::Class;
    match self.inner.video() {
      Some(video) => {
        let wrapper = crate::bindings::video::VideoJs::new(video);
        let instance = Class::instance(ctx.clone(), wrapper)?;
        ferrijs::js::IntoJs::into_js(instance, &ctx)
      },
      None => Ok(ferrijs::js::Value::new_null(ctx)),
    }
  }

  /// Register a JS snippet to run on every new document before any page
  /// script executes. Mirrors Playwright's
  /// `page.addInitScript(script, arg)` — see
  /// `packages/playwright-core/src/client/page.ts`.
  /// Accepts `Function | string | { path?, content? }` + optional `arg`
  /// exactly like the NAPI binding; all lowering runs in Rust core via
  /// [`ferridriver::options::evaluation_script`].
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `script`, `arg` or `options` cannot be converted, and with the core failure
  /// (`TimeoutError`, `TargetClosedError` or `FerriError`) when the script cannot be registered.
  #[js(rename = "addInitScript")]
  pub async fn add_init_script<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    script: ferrijs::js::Value<'js>,
    arg: Opt<ferrijs::js::Value<'js>>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move {
        let functions =
          crate::bindings::convert::ArgFunctions::from_options(options.0.as_ref(), Some(self.inner.backend_page_id()))?;
        let disposable = if let crate::bindings::convert::ArgFunctions::Expose { .. } = functions {
          let init = crate::bindings::convert::init_script_source_from_js(&ctx, script)?;
          let arg = crate::bindings::convert::quickjs_arg_with_functions(&ctx, arg.0, functions)?;
          self.inner.add_init_script_exposing_functions(init, arg).await
        } else {
          let (init, arg_json) = init_script_from_js(&ctx, script, arg.0)?;
          let options = ferridriver::options::AddInitScriptOptions { arg: arg_json };
          self.inner.add_init_script(init).options(options).await
        }
        .into_js_with(&ctx)?;
        let instance =
          ferrijs::js::Class::instance(ctx.clone(), crate::bindings::disposable::DisposableJs::new(disposable))?;
        ferrijs::js::IntoJs::into_js(instance, &ctx)
      })
      .await
  }

  /// Remove a previously-registered init script by identifier.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the script cannot be
  /// removed.
  #[js(rename = "removeInitScript")]
  pub async fn remove_init_script(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
    identifier: String,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.inner.remove_init_script(&identifier).await.into_js_with(&ctx) })
      .await
  }

  /// Full page rendered as clean Markdown (headings, lists, links, tables
  /// preserved; chrome and boilerplate stripped).
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the page cannot be
  /// read.
  #[js(rename = "markdown")]
  pub async fn markdown(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
  ) -> ferrijs::js::Result<String> {
    call_site
      .scope(async move { self.inner.markdown().await.into_js_with(&ctx) })
      .await
  }

  // ── Element handles ───────────────────────────────────────────────────────

  /// Playwright: `page.querySelector(selector, options?): Promise<ElementHandle | null>`.
  ///
  /// # Errors
  ///
  /// Rejects when reading `options.strict` throws, or on core query failure.
  #[js(rename = "querySelector")]
  pub async fn query_selector<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    selector: String,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<crate::bindings::convert::Null<crate::bindings::element_handle::ElementHandleJs>> {
    self.dollar(call_site, ctx, selector, options).await
  }

  /// Playwright: `page.querySelectorAll(selector): Promise<ElementHandle[]>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure when the query fails.
  #[js(rename = "querySelectorAll")]
  pub async fn query_selector_all(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
    selector: String,
  ) -> ferrijs::js::Result<Vec<crate::bindings::element_handle::ElementHandleJs>> {
    self.dollar_dollar(call_site, ctx, selector).await
  }

  /// Playwright: `page.pause(): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Always throws a `FerriError`: ferridriver has no Inspector to pause in.
  #[js(rename = "pause")]
  pub fn pause(&self, ctx: ferrijs::js::Ctx<'_>) -> ferrijs::js::Result<()> {
    self.inner.pause().into_js_with(&ctx)
  }

  // ── Mouse / keyboard namespaces (Playwright parity) ──────────────────────

  /// `page.mouse.*` namespace: `click`, `dblclick`, `down`, `up`, `wheel`.
  /// Exposed as a JS property, matching Playwright.
  #[js(get, rename = "mouse")]
  #[must_use]
  pub fn mouse(&self) -> MouseJs {
    MouseJs::new(self.inner.clone())
  }

  /// `page.keyboard.*` namespace: `down`, `up`, `press` (no selector; acts on
  /// the currently focused element). Exposed as a JS property.
  #[js(get, rename = "keyboard")]
  #[must_use]
  pub fn keyboard(&self) -> KeyboardJs {
    KeyboardJs::new(self.inner.clone())
  }

  /// `page.localStorage` — the `localStorage` area for the page's
  /// current origin. Exposed as a JS property, matching Playwright.
  #[js(get, rename = "localStorage")]
  #[must_use]
  pub fn local_storage(&self) -> crate::bindings::web_storage::WebStorageJs {
    crate::bindings::web_storage::WebStorageJs::new(
      self.inner.clone(),
      ferridriver::options::WebStorageKind::Local,
    )
  }

  /// `page.sessionStorage` — the `sessionStorage` area for the page's
  /// current origin. Exposed as a JS property, matching Playwright.
  #[js(get, rename = "sessionStorage")]
  #[must_use]
  pub fn session_storage(&self) -> crate::bindings::web_storage::WebStorageJs {
    crate::bindings::web_storage::WebStorageJs::new(
      self.inner.clone(),
      ferridriver::options::WebStorageKind::Session,
    )
  }

  // ── Event emitter (Playwright parity) ────────────────────────────────────

  /// Node's `listeners(type)` — the callbacks attached to `event`, in
  /// the order they will fire.
  ///
  /// # Errors
  ///
  /// Throws an `Error` when the context's page-callback registry is missing, or when a saved listener cannot be
  /// restored.
  #[js(rename = "listeners")]
  pub fn listeners<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    event: String,
  ) -> ferrijs::js::Result<Vec<ferrijs::js::Value<'js>>> {
    self.listeners_impl(&ctx, &event)
  }

  /// `page.removeAllListeners(type?, options?)`.
  ///
  /// # Errors
  ///
  /// Throws an `Error` when the context's page-callback registry is missing, or when the promise for `options` cannot
  /// be created.
  #[js(rename = "removeAllListeners")]
  pub fn remove_all_listeners<'js>(
    this: This<Class<'js, Self>>,
    ctx: ferrijs::js::Ctx<'js>,
    event: Opt<String>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    Self::remove_all_listeners_impl(this, &ctx, event.0.as_deref(), options)
  }

  // ── Misc page surface (Playwright parity) ────────────────────────────────

  /// `page.requestGC()`. Forces a garbage-collection pass in the
  /// page's JS engine (Playwright parity).
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the page cannot collect
  /// garbage.
  #[js(rename = "requestGC")]
  pub async fn request_gc(&self, call_site: crate::bindings::CallSite, ctx: ferrijs::js::Ctx<'_>) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.inner.request_gc().await.into_js_with(&ctx) })
      .await
  }

  /// Playwright: `page.workers(): Worker[]`.
  /// Playwright: `page.requests(): Promise<Request[]>`; the array is
  /// already at hand, so it is returned as `consoleMessages` returns its own.
  ///
  /// # Errors
  ///
  /// Throws when a `Request` instance cannot be created in this context.
  #[js(rename = "requests")]
  pub fn requests<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<Vec<ferrijs::js::Value<'js>>> {
    self
      .inner
      .requests()
      .into_iter()
      .map(|request| {
        let page = Some(self.inner.clone());
        ferrijs::js::IntoJs::into_js(crate::bindings::identity::RequestObject { request, page }, &ctx)
      })
      .collect()
  }

  /// # Errors
  ///
  /// Throws when a `Worker` instance cannot be created in this context.
  #[js(rename = "workers")]
  pub fn workers<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<Vec<ferrijs::js::Class<'js, crate::bindings::worker::WorkerJs>>> {
    self
      .inner
      .workers()
      .into_iter()
      .map(|worker| crate::bindings::identity::worker_object(&ctx, worker))
      .collect()
  }

  /// `page.consoleMessages(options?)`.
  ///
  /// # Errors
  ///
  /// Throws when reading `options.filter` throws, or when a `ConsoleMessage` instance cannot be created.
  #[js(rename = "consoleMessages")]
  pub fn console_messages<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<Vec<ferrijs::js::Value<'js>>> {
    self.console_messages_impl(&ctx, &options)
  }

  /// `page.clearConsoleMessages()`. Drops the retained console history.
  #[js(rename = "clearConsoleMessages")]
  pub fn clear_console_messages(&self) {
    self.inner.clear_console_messages();
  }

  /// `page.pageErrors(options?)`.
  ///
  /// # Errors
  ///
  /// Throws when reading `options.filter` throws, or when a native `Error` cannot be built.
  #[js(rename = "pageErrors")]
  pub fn page_errors<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<Vec<ferrijs::js::Value<'js>>> {
    self.page_errors_impl(&ctx, &options)
  }

  /// `page.clearPageErrors()`. Drops the retained page-error history.
  #[js(rename = "clearPageErrors")]
  pub fn clear_page_errors(&self) {
    self.inner.clear_page_errors();
  }

  /// Playwright: `page.waitForNavigation(options?: { timeout?, url?,
  /// waitUntil? }): Promise<Response | null>`.
  #[js(rename = "waitForNavigation")]
  #[must_use]
  pub fn wait_for_navigation<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Promised<
    impl std::future::Future<
      Output = ferrijs::js::Result<crate::bindings::convert::Null<crate::bindings::identity::ResponseObject>>,
    > + 'js,
  > {
    self.wait_for_navigation_impl(call_site, ctx, &options)
  }

  /// `page.setExtraHTTPHeaders(headers)`. Sends `headers` (a plain
  /// `Record<string, string>`) with every subsequent request.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `headers` is not an object of strings, and with the core failure
  /// (`TimeoutError`, `TargetClosedError` or `FerriError`) when the headers cannot be set.
  #[js(rename = "setExtraHTTPHeaders")]
  pub async fn set_extra_http_headers<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    headers: ferrijs::js::Value<'js>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move {
        let map = crate::bindings::convert::parse_extra_headers(&ctx, headers)?;
        self.inner.set_extra_http_headers(map).await.into_js_with(&ctx)
      })
      .await
  }

  /// `page.bringToFront()`. Activates the page (brings its tab to front).
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the page cannot be
  /// activated.
  #[js(rename = "bringToFront")]
  pub async fn bring_to_front(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.inner.bring_to_front().await.into_js_with(&ctx) })
      .await
  }

  /// Playwright: `page.viewportSize(): null | { width, height }` — a
  /// synchronous accessor over the tracked emulated viewport; `null`
  /// when no viewport emulation is applied.
  ///
  /// # Errors
  ///
  /// Throws when the result object cannot be created.
  #[js(rename = "viewportSize")]
  pub fn viewport_size<'js>(&self, ctx: ferrijs::js::Ctx<'js>) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    match self.inner.viewport_size() {
      None => Ok(ferrijs::js::Value::new_null(ctx)),
      Some(size) => {
        let obj = ferrijs::js::Object::new(ctx.clone())?;
        obj.set("width", size.width)?;
        obj.set("height", size.height)?;
        Ok(obj.into_value())
      },
    }
  }

  /// `page.context()`. Returns the `BrowserContext` this page belongs to.
  #[js(rename = "context")]
  /// Playwright: `page.coverage`. Chromium only.
  #[js(get, rename = "coverage")]
  #[must_use]
  pub fn coverage(&self) -> crate::bindings::coverage::CoverageJs {
    crate::bindings::coverage::CoverageJs::new(self.inner.coverage())
  }

  /// Playwright 1.64: `page.screencast`.
  #[js(get, rename = "screencast")]
  #[must_use]
  pub fn screencast(&self) -> screencast::ScreencastJs {
    screencast::ScreencastJs::new(self.inner.screencast())
  }

  /// `page.clock` — the owning context's fake-time controller
  /// (Playwright: `page.clock` IS `context.clock`).
  ///
  /// # Errors
  ///
  /// Throws when the `Clock` instance cannot be created in this context.
  #[js(get, rename = "clock")]
  pub fn clock<'js>(&self, ctx: ferrijs::js::Ctx<'js>) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    let Some(cref) = self.inner.context() else {
      return Ok(ferrijs::js::Value::new_null(ctx));
    };
    let wrapper = crate::bindings::clock::ClockJs::new(std::sync::Arc::new(cref.clone()));
    let instance = ferrijs::js::Class::instance(ctx.clone(), wrapper)?;
    ferrijs::js::IntoJs::into_js(instance, &ctx)
  }

  /// `page.request` — the owning context's context-bound HTTP client
  /// (Playwright: `page.request` IS `context.request`). Cookies flow
  /// both ways between these requests and the browser context.
  ///
  /// # Errors
  ///
  /// Throws when the `APIRequestContext` instance cannot be created in this context.
  #[js(get, rename = "request")]
  pub fn request<'js>(&self, ctx: ferrijs::js::Ctx<'js>) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    let Some(client) = self.inner.request() else {
      return Ok(ferrijs::js::Value::new_null(ctx));
    };
    let wrapper = crate::bindings::http_client::HttpClientJs::new(std::sync::Arc::new(client));
    let instance = ferrijs::js::Class::instance(ctx.clone(), wrapper)?;
    ferrijs::js::IntoJs::into_js(instance, &ctx)
  }

  /// # Errors
  ///
  /// Throws when the `BrowserContext` instance cannot be created in this context.
  pub fn context<'js>(&self, ctx: ferrijs::js::Ctx<'js>) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    let Some(cref) = self.inner.context() else {
      return Ok(ferrijs::js::Value::new_null(ctx));
    };
    ferrijs::js::IntoJs::into_js(crate::bindings::identity::context_object(&ctx, cref.clone())?, &ctx)
  }

  /// Playwright: `page.opener(): Promise<null | Page>` — the page that
  /// opened this popup via `window.open` / `target=_blank`; `null` for
  /// non-popup pages and once the opener has closed. The lookup itself
  /// is synchronous (a weak upgrade); `Promised` keeps Playwright's
  /// promise-returning signature.
  #[js(rename = "opener")]
  #[must_use]
  pub fn opener<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Promised<impl std::future::Future<Output = ferrijs::js::Result<ferrijs::js::Value<'js>>> + 'js> {
    let opener = self.inner.opener();
    ferrijs::js::Promised::from(async move {
      let Some(opener) = opener else {
        return Ok(ferrijs::js::Value::new_null(ctx.clone()));
      };
      let instance = crate::bindings::identity::page_object(&ctx, opener)?;
      ferrijs::js::IntoJs::into_js(instance, &ctx)
    })
  }

  /// ferridriver-specific (NOT Playwright): click at viewport
  /// coordinates without a selector. Playwright equivalent: `mouse.click(x, y)`.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the click fails.
  #[js(rename = "clickAt")]
  pub async fn click_at(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
    x: f64,
    y: f64,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.inner.click_at(x, y).await.into_js_with(&ctx) })
      .await
  }

  /// ferridriver-specific (NOT Playwright): interpolated mouse move
  /// from `(fromX, fromY)` to `(toX, toY)` in `steps` points. Playwright
  /// equivalent: `mouse.move(x, y, { steps })`.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the mouse cannot be
  /// moved.
  #[js(rename = "moveMouseSmooth")]
  pub async fn move_mouse_smooth(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
    steps: u32,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move {
        self
          .inner
          .move_mouse_smooth(from_x, from_y, to_x, to_y, steps)
          .await
          .into_js_with(&ctx)
      })
      .await
  }

  // ── Emulation (page-scoped Playwright API) ───────────────────────────────

  /// Override the viewport size for this page. Playwright public:
  /// `page.setViewportSize({ width, height })`.
  /// Playwright: `page.setViewportSize({ width, height })` — a single
  /// object, not two positional numbers.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `size` is not `{ width, height }`, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the viewport cannot be resized.
  #[js(rename = "setViewportSize")]
  pub async fn set_viewport_size<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    size: ferrijs::js::Value<'js>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move {
        #[derive(serde::Deserialize)]
        struct Size {
          width: i64,
          height: i64,
        }
        let s: Size = crate::bindings::convert::serde_from_js(&ctx, size)?;
        self.inner.set_viewport_size((s.width, s.height)).await.into_js_with(&ctx)
      })
      .await
  }

  /// Emulate media features. Accepts Playwright's
  /// `{ media?, colorScheme?, reducedMotion?, forcedColors?, contrast? }`
  /// option bag — each call is a partial update layered on top of the
  /// page's persistent emulated-media state.
  ///
  /// # Errors
  ///
  /// Rejects when reading `options` throws, and with the core failure (`TimeoutError`, `TargetClosedError` or
  /// `FerriError`) when the emulation cannot be applied.
  #[js(rename = "emulateMedia")]
  pub async fn emulate_media<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move {
        let opts = parse_emulate_media_options(&ctx, options)?;
        self.inner.emulate_media().options(opts).await.into_js_with(&ctx)
      })
      .await
  }

  // ── Screenshots / PDF (return raw bytes; pair with `artifacts.writeBytes`) ─

  /// Capture the page as a PNG (raw bytes — `Uint8Array` in JS). Pair with
  /// `await artifacts.writeBytes('page.png', bytes)` to save to disk.
  /// Optional `options` accept `{ fullPage?: boolean, format?: 'png'|'jpeg'|'webp', quality?: number }`.
  /// ferridriver extension: `page.checkAccessibility(options?)`.
  ///
  /// Not a Playwright method — Playwright's `page.accessibility` is the
  /// accessibility TREE, which is a different question. This runs
  /// axe-core and reports what it found.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the audit fails.
  #[js(rename = "checkAccessibility")]
  pub async fn check_accessibility<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.check_accessibility_impl(&ctx, options).await })
      .await
  }

  /// ferridriver extension: `page.developerTools()`.
  ///
  /// The tools the page offers about itself, from its own answer to a
  /// `devtoolstooldiscovery` event. Empty where it offers none.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the tool list cannot be
  /// read.
  #[js(rename = "developerTools")]
  pub async fn developer_tools<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.developer_tools_impl(&ctx).await })
      .await
  }

  /// ferridriver extension: `page.executeDeveloperTool(name, params?)`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `args` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the tool fails.
  #[js(rename = "executeDeveloperTool")]
  pub async fn execute_developer_tool<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    name: String,
    params: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.execute_developer_tool_impl(&ctx, &name, params).await })
      .await
  }

  #[js(get)]
  #[must_use]
  pub fn webmcp(&self) -> crate::bindings::web_mcp::WebMcpJs {
    crate::bindings::web_mcp::WebMcpJs::new(self.inner.webmcp())
  }

  /// ferridriver extension: `page.takeHeapSnapshot()`.
  ///
  /// Captures a V8 heap snapshot, garbage collected first, and hands
  /// back a handle with the queries on it. Chromium-only: the format is
  /// V8's, so `webkit` and `bidi` throw `Unsupported`.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`), a `FerriError` off
  /// Chromium, when the snapshot cannot be taken.
  #[js(rename = "takeHeapSnapshot")]
  pub async fn take_heap_snapshot<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.take_heap_snapshot_impl(&ctx).await })
      .await
  }

  /// ferridriver extension: `page.checkPageQuality(options?)`.
  ///
  /// The Lighthouse SEO, Best Practices, and Security header audits over the
  /// live page. Pass `{ only?, exclude?, categories?, includeNotApplicable? }`
  /// to filter which audits run or appear in the report.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the check fails.
  #[js(rename = "checkPageQuality")]
  pub async fn check_page_quality<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.check_page_quality_impl(&ctx, options).await })
      .await
  }

  /// ferridriver extension: `page.analyzePerformance(options?)`.
  ///
  /// Records a Chrome performance trace (plus optional JS/CSS coverage and
  /// Blink selector stats) and returns Core Web Vitals, Lighthouse v12
  /// Performance scoring, Lantern simulated projections, main-thread
  /// diagnostics, waterfall requests, and `DevTools` insights. Chromium only.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, a sandbox error
  /// when `saveTracePath` is not writable, and with the core failure
  /// (`TimeoutError`, `TargetClosedError` or `FerriError`) when tracing or
  /// analysis fails.
  #[js(rename = "analyzePerformance")]
  pub async fn analyze_performance<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.analyze_performance_impl(&ctx, options).await })
      .await
  }

  /// ferridriver extension: `page.audit(options?)`.
  ///
  /// Runs a unified Lighthouse-style audit across Performance, Accessibility,
  /// Best Practices, SEO, and Security headers, computing 0–100 category
  /// scores and evaluating optional CI budget thresholds.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, a sandbox error
  /// when `saveTracePath` is not writable, and with the core failure
  /// (`TimeoutError`, `TargetClosedError` or `FerriError`) when the audit fails.
  #[js(rename = "audit")]
  pub async fn audit<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.audit_impl(&ctx, options).await })
      .await
  }

  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the capture fails.
  #[js(rename = "screenshot")]
  pub async fn screenshot<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Buffer> {
    call_site
      .scope(async move { self.screenshot_impl(&ctx, options).await })
      .await
  }

  /// Capture a single element as PNG bytes.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the element cannot be
  /// captured.
  #[js(rename = "screenshotElement")]
  pub async fn screenshot_element(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
    selector: String,
  ) -> ferrijs::js::Result<ferrijs::js::Buffer> {
    call_site
      .scope(async move { self.inner.screenshot_element(&selector).await.into_js_with(&ctx).map(ferrijs::js::Buffer) })
      .await
  }

  /// Render the current page as a PDF (raw bytes). Accepts a Playwright-shape
  /// options object: `{ format?, landscape?, printBackground?, scale?, ... }`.
  /// Pair with `await artifacts.writeBytes('page.pdf', bytes)` to save.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`), a `FerriError` off Chromium, when the PDF cannot be produced.
  #[js(rename = "pdf")]
  pub async fn pdf<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Buffer> {
    call_site.scope(async move { self.pdf_impl(&ctx, options).await }).await
  }

  /// Start the Chromium `DevTools` performance trace. Chromium only; the
  /// returned events are consumed by `stopTracing`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `categories` is not an array of strings, and with the core failure
  /// (`TimeoutError`, `TargetClosedError` or `FerriError`) when the trace cannot start.
  #[js(rename = "startTracing")]
  pub async fn start_tracing<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    categories: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.start_tracing_impl(&ctx, categories).await })
      .await
  }

  /// End the Chromium `DevTools` performance trace and return its events.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the trace cannot be
  /// stopped.
  #[js(rename = "stopTracing")]
  pub async fn stop_tracing<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site.scope(async move { self.stop_tracing_impl(&ctx).await }).await
  }

  /// Read the Chromium `DevTools` performance counters for this page.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the counters cannot be
  /// read.
  #[js(rename = "metrics")]
  pub async fn metrics<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site.scope(async move { self.metrics_impl(&ctx).await }).await
  }

  /// Start Chromium's precise JavaScript coverage counters.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, an `Error` when coverage is already started, and the
  /// core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the page has no browser context or the
  /// coverage session fails.
  #[js(rename = "startJSCoverage")]
  pub async fn start_js_coverage<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.start_js_coverage_impl(&ctx, options).await })
      .await
  }

  /// Collect and reset Chromium's precise JavaScript coverage counters.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when coverage has not been started, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the coverage cannot be read.
  #[js(rename = "takeJSCoverage")]
  pub async fn take_js_coverage<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.take_js_coverage_impl(&ctx).await })
      .await
  }

  /// Stop Chromium's precise JavaScript coverage counters.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when coverage has not been started, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the coverage cannot be read or stopped.
  #[js(rename = "stopJSCoverage")]
  pub async fn stop_js_coverage<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.stop_js_coverage_impl(&ctx).await })
      .await
  }

  /// Start Chromium's sampled JavaScript CPU profiler.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when profiling is already started, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the page has no browser context or the profiler session fails.
  #[js(rename = "startCPUProfile")]
  pub async fn start_cpu_profile<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.start_cpu_profile_impl(&ctx).await })
      .await
  }

  /// Stop Chromium's sampled JavaScript CPU profiler and return its profile.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when profiling has not been started, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the profile cannot be read or stopped.
  #[js(rename = "stopCPUProfile")]
  pub async fn stop_cpu_profile<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.stop_cpu_profile_impl(&ctx).await })
      .await
  }

  // ── Lifecycle ─────────────────────────────────────────────────────────────

  /// Close the page. Accepts `{ runBeforeUnload?, reason? }` to mirror
  /// Playwright's `page.close(options?)`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the page cannot be closed.
  #[js(rename = "close")]
  pub async fn close<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move {
        let opts = parse_page_close_options(&ctx, options)?;
        self.inner.close().maybe_options(opts).await.into_js_with(&ctx)?;
        // The `close` listeners, those of a context this page owns too, run
        // before this resolves, and before they are let go below.
        crate::bindings::listeners::drain(&ctx).await;
        // One that asked its user first may be open still, and in use.
        if !self.inner.is_closed() {
          return Ok(());
        }
        let page_key = self.inner.backend_page_id();
        with_page_callbacks(&ctx, |r| {
          r.remove_routes_for_owner(&RouteOwner::Page(page_key));
          r.remove_ws_callbacks_for_owner(&RouteOwner::Page(page_key));
          r.remove_exposed_for_page(page_key);
        });
        release_socket_routes(&ctx, RouteOwner::Page(page_key));
        crate::bindings::listeners::remove_all(&ctx, &crate::bindings::listeners::Emitter::Page(page_key), None);
        Ok(())
      })
      .await
  }

  /// Set the default timeout for all non-navigation operations
  /// (milliseconds). Mirrors Playwright's `page.setDefaultTimeout(timeout)`.
  #[js(rename = "setDefaultTimeout")]
  pub fn set_default_timeout(&self, timeout: ferrijs::js::Opt<Option<f64>>) {
    self.inner.set_default_timeout(crate::bindings::convert::default_timeout(timeout.0.flatten()));
  }

  /// Set the default timeout for navigation-family operations
  /// (`goto`, `reload`, `goBack`, `goForward`, `waitForUrl`). Mirrors
  /// Playwright's `page.setDefaultNavigationTimeout(timeout)`.
  #[js(rename = "setDefaultNavigationTimeout")]
  pub fn set_default_navigation_timeout(&self, timeout: ferrijs::js::Opt<Option<f64>>) {
    let timeout = crate::bindings::convert::default_timeout(timeout.0.flatten());
    self.inner.set_default_navigation_timeout(timeout);
  }

  /// Whether the page has been closed.
  #[js(rename = "isClosed")]
  #[must_use]
  pub fn is_closed(&self) -> bool {
    self.inner.is_closed()
  }

  // ── Network interception ─────────────────────────────────────────────────

  /// Mirrors Playwright `page.route(url, handler)`. Registers a JS
  /// callback to intercept requests matching `url` (`string | RegExp`).
  /// The callback receives a `Route` instance and must call exactly one
  /// of `route.fulfill()`, `route.continue()`, or `route.abort()` to
  /// resume the request.
  ///
  /// Cross-task dispatch: the Rust route handler runs inside the
  /// backend's network listener (a separate tokio task from the
  /// script's JS context). The handler stashes the JS callback in the
  /// native `RouteRegistry` userdata keyed by ID at registration
  /// time; when a request matches, the handler spawns a task that
  /// `async_with`s back into the script's `AsyncContext`, looks up the
  /// callback by ID, and invokes it with a fresh `RouteJs` wrapper.
  /// The engine's scheduler serialises the dispatch against the
  /// script's own `await` points so JS-side state stays consistent.
  ///
  /// # Errors
  ///
  /// Throws a `TypeError` when `url` is neither a glob, a `RegExp` nor a predicate, and an `Error` when the page has
  /// no VM handle. The promise rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`)
  /// when the route cannot be registered.
  #[js(rename = "route")]
  pub fn route<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    url: ferrijs::js::Value<'js>,
    handler: ferrijs::js::Function<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<
    ferrijs::js::Promised<impl std::future::Future<Output = ferrijs::js::Result<ferrijs::js::Value<'js>>> + 'js>,
  > {
    let vm = self.vm.clone().ok_or_else(|| {
      throw_named(
        &ctx,
        "Error",
        "page.route requires the script engine's VM handle (install_page)",
      )
    })?;
    let prepared = routing::prepare_route(
      &ctx,
      vm,
      self.route_owner(),
      ferridriver::route::RoutedOn::Page(self.inner.clone()),
      &url,
      handler,
      &options,
    )?;
    let inner = self.inner.clone();
    Ok(ferrijs::js::Promised::from(async move {
      let disposable = inner
        .add_route(prepared.matcher, prepared.handler, prepared.times)
        .await
        .into_js_with(&ctx)?;
      let instance =
        ferrijs::js::Class::instance(ctx.clone(), crate::bindings::disposable::DisposableJs::new(disposable))?;
      ferrijs::js::IntoJs::into_js(instance, &ctx)
    }))
  }

  /// Mount an in-process `ferrimock`-backed mock router on this page.
  ///
  /// Automatically drains any `http.*` / `graphql.*` / `mcp.*` / `ai.*`
  /// handlers registered via `import { http, graphql, mcp, ai, ... } from 'ferrimock'`
  /// in the shared `QuickJS` VM (unless `drainRegistered: false`), and
  /// additionally loads optional declarative `dir`, `file`, `files`, `path`,
  /// `yaml`, `json`, or `har` mock sources with optional `url` pre-filtering
  /// and `harOptions`. Accepts either `page.routeMock(options?)` or
  /// `page.routeMock(handlersArray, options?)`.
  ///
  /// Returns a [`crate::bindings::MockRouteHandleJs`] with `dispose()`,
  /// `stats()`, `coverage()`, `unmatched()`, and `verify(id, expected?)`.
  ///
  /// # Errors
  ///
  /// Throws a `TypeError` when `options` is malformed, or rejects when loading
  /// declarative mocks or installing interception fails.
  #[js(rename = "routeMock")]
  pub fn route_mock<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
    extra_options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<
    ferrijs::js::Promised<impl std::future::Future<Output = ferrijs::js::Result<ferrijs::js::Value<'js>>> + 'js>,
  > {
    let prepared = crate::bindings::mock::prepare_route_mock(&ctx, self.vm.clone(), &options, &extra_options, &self.inner.mock_state())?;
    let inner = self.inner.clone();
    Ok(ferrijs::js::Promised::from(async move {
      let router = prepared.finalize().await.into_js_with(&ctx)?;
      let disposable = inner.route_mock(Arc::clone(&router)).await.into_js_with(&ctx)?;
      let handle = ferrijs::js::Class::instance(
        ctx.clone(),
        crate::bindings::mock::register_mounted_mock(&ctx, inner.context().cloned(), router, disposable),
      )?;
      ferrijs::js::IntoJs::into_js(handle, &ctx)
    }))
  }

  /// Playwright: `page.routeWebSocket(url, handler)`. Intercepts
  /// WebSocket connections matching `url` (glob string or `RegExp`); the
  /// handler receives a live `WebSocketRoute`. Cross-task dispatch mirrors
  /// `page.route` — the handler is restored + invoked inside `async_with!`,
  /// awaited so the driver observes `connectToServer()` before opening.
  ///
  /// # Errors
  ///
  /// Throws a `TypeError` when `url` is neither a glob nor a `RegExp`, and an `Error` when the page has no VM handle.
  /// The promise rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the route
  /// cannot be registered.
  #[js(rename = "routeWebSocket")]
  pub fn route_web_socket<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    url: ferrijs::js::Value<'js>,
    handler: ferrijs::js::Function<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Promised<impl std::future::Future<Output = ferrijs::js::Result<()>> + 'js>> {
    let vm = self.vm.clone().ok_or_else(|| {
      throw_named(
        &ctx,
        "Error",
        "page.routeWebSocket requires the script engine's VM handle (install_page)",
      )
    })?;
    let (matcher, rust_handler) = routing::prepare_ws_route(&ctx, vm, self.route_owner(), &url, handler)?;
    let inner = self.inner.clone();
    Ok(ferrijs::js::Promised::from(async move {
      let routed = inner.add_web_socket_route(matcher, rust_handler).await;
      routed.map(drop).into_js_with(&ctx)
    }))
  }

  /// Playwright: `page.routeFromHAR(har, options?)`. Replay-only.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the archive cannot be served. A HAR path the sandbox does not let this
  /// script read (or write, with `update`) is refused first.
  #[js(rename = "routeFromHAR")]
  pub async fn route_from_har<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    har: String,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move {
        let opts = parse_har_options(&ctx, &options)?;
        check_har_paths(&ctx, &har, &opts)?;
        self
          .inner
          .route_from_har(std::path::Path::new(&har))
          .options(opts)
          .await
          .map(drop)
          .into_js_with(&ctx)
      })
      .await
  }

  /// `page.unroute(string | RegExp | ((url: URL) => boolean))`. A
  /// predicate is matched by `===` identity against the function passed
  /// to `route`, then its always-true core matcher is dropped by `Arc`
  /// identity so sibling predicate routes survive.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `url` is neither a glob, a `RegExp` nor a predicate, and with the core failure
  /// (`TimeoutError`, `TargetClosedError` or `FerriError`) when the route cannot be removed.
  #[js(rename = "unroute")]
  pub async fn unroute<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    url: ferrijs::js::Value<'js>,
    handler: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move {
        for (matcher, handler_id) in routing::prepare_unroute(&ctx, &self.route_owner(), &url, &handler)? {
          self
            .inner
            .remove_route(&matcher, handler_id)
            .await
            .into_js_with(&ctx)?;
        }
        Ok(())
      })
      .await
  }

  /// `page.unrouteAll(options?: { behavior?: 'wait' | 'ignoreErrors' | 'default' })`.
  /// Removes every route registered via `page.route`, clearing the script-side
  /// predicate/handler tables too.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options.behavior` is not `'wait'`, `'ignoreErrors'` or `'default'`, and with
  /// the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the routes cannot be removed.
  #[js(rename = "unrouteAll")]
  pub async fn unroute_all<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move {
        let behavior = routing::parse_unroute_all_behavior(&ctx, options)?;
        let options = ferridriver::options::UnrouteAllOptions { behavior };
        self.inner.unroute_all().options(options).await.into_js_with(&ctx)?;
        with_page_callbacks(&ctx, |r| r.remove_routes_for_owner(&self.route_owner()));
        Ok(())
      })
      .await
  }

  /// `page.addLocatorHandler(locator, handler, options?: { times?, noWaitAfter? })`.
  /// Registers `handler` to run whenever `locator` becomes visible during an
  /// actionability wait (dismissing overlays/modals). Mirrors Playwright
  /// `client/page.ts:397`.
  ///
  /// # Errors
  ///
  /// Throws an `Error` when the page has no VM handle, and the core failure (`TimeoutError`, `TargetClosedError` or
  /// `FerriError`) when core refuses the handler.
  #[js(rename = "addLocatorHandler")]
  pub fn add_locator_handler<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    locator: ferrijs::js::Class<'js, LocatorJs>,
    handler: ferrijs::js::Function<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    self.add_locator_handler_impl(&ctx, &locator, handler, &options)
  }

  /// `page.removeLocatorHandler(locator)`. Drops every handler registered for
  /// `locator` (by selector) and releases the persisted JS callbacks. Mirrors
  /// Playwright `client/page.ts:423`.
  #[js(rename = "removeLocatorHandler")]
  pub fn remove_locator_handler<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    locator: ferrijs::js::Class<'js, LocatorJs>,
  ) {
    self.remove_locator_handler_impl(&ctx, &locator);
  }

  /// `page.pickLocator(): Promise<Locator>`. Highlights elements under the
  /// cursor and resolves with a Locator for the element the user clicks.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when picking fails or is
  /// cancelled.
  #[js(rename = "pickLocator")]
  pub async fn pick_locator(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
  ) -> ferrijs::js::Result<LocatorJs> {
    call_site
      .scope(async move {
        let loc = self.inner.pick_locator().await.into_js_with(&ctx)?;
        Ok(LocatorJs::new(loc))
      })
      .await
  }

  /// `page.cancelPickLocator(): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the pick cannot be
  /// cancelled.
  #[js(rename = "cancelPickLocator")]
  pub async fn cancel_pick_locator(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.inner.cancel_pick_locator().await.into_js_with(&ctx) })
      .await
  }

  /// `page.hideHighlight(): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the highlight cannot be
  /// hidden.
  #[js(rename = "hideHighlight")]
  pub async fn hide_highlight(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.inner.hide_highlight().await.into_js_with(&ctx) })
      .await
  }

  // ── Live visual UI annotations (Modes A, B, and C) ───────────────────────

  /// `page.annotateSupport(): "full" | "unsupported"` — synchronous capability
  /// probe for live visual UI annotations on this page's backend.
  #[js(rename = "annotateSupport")]
  #[must_use]
  pub fn annotate_support(&self) -> &'static str {
    self.annotate_support_impl()
  }

  /// `page.annotate(options?): Promise<AnnotationBatch>` — Mode A interactive
  /// annotation session: mounts the in-page HUD, waits for the human to
  /// drop pins and submit, resolves 3-tier provenance, and returns the
  /// finalized `AnnotationBatch`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, a
  /// `PermissionDeniedError` when `workspaceRoot` or `artifactDir` exceeds the
  /// realm's filesystem permissions, or the core failure (`UnsupportedError`,
  /// `TimeoutError`, `TargetClosedError`, or `FerriError`).
  #[js(rename = "annotate")]
  pub async fn annotate<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.annotate_impl(&ctx, options).await })
      .await
  }

  /// `page.enableAnnotations(options?): Promise<void>` — Mode B always-on
  /// floating annotation HUD (`Alt+Shift+A` toggle) that queues submitted
  /// batches into this page's annotation store.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, a
  /// `PermissionDeniedError` when `workspaceRoot` or `artifactDir` exceeds the
  /// realm's filesystem permissions, or the core failure (`UnsupportedError`,
  /// `TargetClosedError`, or `FerriError`).
  #[js(rename = "enableAnnotations")]
  pub async fn enable_annotations<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.enable_annotations_impl(&ctx, options).await })
      .await
  }

  /// `page.disableAnnotations(): Promise<void>` — disable an active Mode B
  /// annotation HUD on this page.
  #[js(rename = "disableAnnotations")]
  pub async fn disable_annotations(&self, call_site: crate::bindings::CallSite) {
    call_site
      .scope(async move {
        self.disable_annotations_impl().await;
      })
      .await;
  }

  /// `page.answerAnnotation(batchId, pin, message, options?)` — tell the person something
  /// about a sent pin, optionally settling it.
  ///
  /// # Errors
  ///
  /// Rejects for an unknown batch or pin, an empty message, or an unknown `status`.
  #[js(rename = "answerAnnotation")]
  pub async fn answer_annotation<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    batch_id: String,
    pin: ferrijs::js::Coerced<String>,
    message: String,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move {
        self
          .answer_annotation_impl(&ctx, &batch_id, &pin.0, &message, options)
          .await
      })
      .await
  }

  /// `page.annotationReplies()` — take the messages people wrote about sent pins that
  /// nobody has taken yet.
  ///
  /// # Errors
  ///
  /// Rejects when the result cannot be converted.
  #[js(rename = "annotationReplies")]
  pub async fn annotation_replies<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.annotation_replies_impl(&ctx).await })
      .await
  }

  /// `page.annotations(): Promise<AnnotationBatch[]>` — list all batches
  /// currently retained in this page's annotation store.
  ///
  /// # Errors
  ///
  /// Rejects if serializing the retained batches into JS fails.
  #[js(rename = "annotations")]
  pub async fn annotations<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.annotations_impl(&ctx).await })
      .await
  }

  /// `page.verifyAnnotations(batchOrId, options?): Promise<VerifyReport>` —
  /// Mode C closed-loop visual verification on either a batch id string looked
  /// up in the page store or an `AnnotationBatch` object.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `batchOrId` or `options` is malformed, a
  /// `PermissionDeniedError` when `options.artifactDir` or a JS-supplied
  /// `beforeCleanPath` exceeds the realm's filesystem permissions, an `Error`
  /// when a batch id is not found, or the core failure (`TimeoutError`,
  /// `TargetClosedError`, or `FerriError`).
  #[js(rename = "verifyAnnotations")]
  pub async fn verify_annotations<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    batch_or_id: ferrijs::js::Value<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.verify_annotations_impl(&ctx, batch_or_id, options).await })
      .await
  }

  // ── Network lifecycle waits ──────────────────────────────────────────────
  //
  // Mirror Playwright's `page.waitForRequest` / `page.waitForResponse` /
  // `page.waitForEvent('websocket')` — return live `RequestJs` /
  // `ResponseJs` / `WebSocketJs` so callers can inspect headers, body,
  // failure, etc.

  /// `page.waitForRequest(string | RegExp | ((r: Request) => boolean |
  /// Promise<boolean>), options?: { timeout? })`.
  #[js(rename = "waitForRequest")]
  #[must_use]
  pub fn wait_for_request<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    url: ferrijs::js::Value<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Promised<
    impl std::future::Future<Output = ferrijs::js::Result<ferrijs::js::Value<'js>>> + 'js,
  > {
    self.wait_for_request_impl(call_site, ctx, &url, options)
  }

  /// `page.waitForResponse(string | RegExp | ((r: Response) => boolean |
  /// Promise<boolean>), options?: { timeout? })`.
  #[js(rename = "waitForResponse")]
  #[must_use]
  pub fn wait_for_response<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    url: ferrijs::js::Value<'js>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Promised<
    impl std::future::Future<Output = ferrijs::js::Result<ferrijs::js::Value<'js>>> + 'js,
  > {
    self.wait_for_response_impl(call_site, ctx, &url, options)
  }

  /// `page.waitForEvent(event, optionsOrPredicate?)`. The second
  /// argument is a predicate function, a `{ predicate?, timeout? }`
  /// bag (Playwright shape), or a bare timeout in ms (ferridriver
  /// extension). The predicate receives the same live event object a
  /// `page.on` listener would and the wait resolves on the first event
  /// for which it returns truthy.
  #[js(rename = "waitForEvent")]
  #[must_use]
  pub fn wait_for_event<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    event: String,
    options_or_predicate: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Promised<impl std::future::Future<Output = ferrijs::js::Result<ferrijs::js::Value<'js>>> + 'js> {
    self.wait_for_event_impl(call_site, ctx, event, options_or_predicate)
  }

  // ── Frames (sync, Playwright parity) ─────────────────────
  //
  // Mirrors `packages/playwright-core/src/client/page.ts`
  // — `mainFrame`, `frames`, `frame(selector)` are all sync and read
  // from the page-owned [`ferridriver::frame_cache::FrameCache`].

  /// Main frame of this page. Playwright: `page.mainFrame(): Frame`.
  /// Always returns a Frame — the cache is seeded inside `Page::new` /
  /// `Page::with_context` before the Page is handed out.
  ///
  /// # Errors
  ///
  /// Throws when the `Frame` instance cannot be created in this context.
  #[js(rename = "mainFrame")]
  pub fn main_frame<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Class<'js, crate::bindings::frame::FrameJs>> {
    crate::bindings::identity::frame_object(&ctx, self.inner.main_frame())
  }

  /// All non-detached frames on the page. Playwright:
  /// `page.frames(): Frame[]`.
  ///
  /// # Errors
  ///
  /// Throws when a `Frame` instance cannot be created in this context.
  #[js(rename = "frames")]
  pub fn frames<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<Vec<ferrijs::js::Class<'js, crate::bindings::frame::FrameJs>>> {
    self
      .inner
      .frames()
      .into_iter()
      .map(|frame| crate::bindings::identity::frame_object(&ctx, frame))
      .collect()
  }

  /// Playwright: `page.getByRef(ref: string): Locator`.
  #[js(rename = "getByRef")]
  #[must_use]
  pub fn get_by_ref(&self, aria_ref: String) -> crate::bindings::locator::LocatorJs {
    crate::bindings::locator::LocatorJs::new(self.inner.get_by_ref(&aria_ref))
  }

  /// Locate a frame by name or URL.
  ///
  /// # Errors
  ///
  /// Throws when reading `selector.name` or `selector.url` throws, or when the `Frame` instance cannot be created.
  #[js(rename = "frame")]
  pub fn frame<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    selector: ferrijs::js::Value<'js>,
  ) -> ferrijs::js::Result<crate::bindings::convert::Null<ferrijs::js::Class<'js, crate::bindings::frame::FrameJs>>> {
    let core_sel = if let Some(s) = selector.as_string() {
      ferridriver::options::FrameSelector::by_name(s.to_string()?)
    } else if let Some(obj) = selector.as_object() {
      let read = |key: &str| -> ferrijs::js::Result<Option<String>> {
        let v: ferrijs::js::Value<'_> = obj
          .get(key)
          .unwrap_or_else(|_| ferrijs::js::Value::new_undefined(ctx.clone()));
        if v.is_undefined() || v.is_null() {
          Ok(None)
        } else if let Some(s) = v.as_string() {
          Ok(Some(s.to_string()?))
        } else {
          Ok(None)
        }
      };
      ferridriver::options::FrameSelector {
        name: read("name")?,
        url: match obj.get::<_, ferrijs::js::Value<'js>>("url")? {
          url if url.is_undefined() || url.is_null() => None,
          url => Some(url_value_to_matcher(&ctx, &url)?),
        },
      }
    } else {
      return Ok(crate::bindings::convert::Null(None));
    };

    if core_sel.is_empty() {
      return Ok(crate::bindings::convert::Null(None));
    }
    let frame = self.inner.frame(core_sel);
    Ok(crate::bindings::convert::Null(
      frame
        .map(|frame| crate::bindings::identity::frame_object(&ctx, frame))
        .transpose()?,
    ))
  }

  /// Playwright: `page.touchscreen: Touchscreen`.
  #[js(rename = "touchscreen", get)]
  #[must_use]
  pub fn touchscreen(&self) -> TouchscreenJs {
    TouchscreenJs {
      page: self.inner.clone(),
    }
  }

  /// ferridriver-specific (NOT Playwright): structured AI snapshot
  /// `{ full: string, incremental?: string, refMap: Record<string, number> }`.
  /// Playwright's public accessibility API is `ariaSnapshot` (string);
  /// this richer shape feeds the MCP server's incremental tracking.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the snapshot cannot be taken.
  #[js(rename = "snapshotForAI")]
  pub async fn snapshot_for_ai<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.snapshot_for_ai_impl(&ctx, options).await })
      .await
  }

  /// ferridriver-specific: structured page extraction (`JSON-LD`, `OpenGraph`,
  /// `<meta>`, HTML `<table>`s, optional Markdown/ARIA summary, and optional
  /// lightweight JSON Schema validation returning `schemaValid` and
  /// `schemaErrors`).
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, or with a
  /// `FerriError` if `options.selector` does not match an element or DOM
  /// extraction fails.
  #[js(rename = "extractStructured")]
  pub async fn extract_structured<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.extract_structured_impl(&ctx, options).await })
      .await
  }

  /// Playwright `page.ariaSnapshot(options?): Promise<string>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the snapshot cannot be taken.
  #[js(rename = "ariaSnapshot")]
  pub async fn aria_snapshot<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<String> {
    call_site
      .scope(async move { self.aria_snapshot_impl(&ctx, options).await })
      .await
  }

  /// Playwright: `page.ariaSnapshotJSON(options?): Promise<AriaSnapshotJSON>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options` is malformed, and with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the snapshot cannot be taken.
  #[js(rename = "ariaSnapshotJSON")]
  pub async fn aria_snapshot_json<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move { self.aria_snapshot_json_impl(&ctx, options).await })
      .await
  }

  /// Playwright: `page.exposeFunction(name, callback)`. Binds
  /// `window[name]` to a page-side proxy that asynchronously invokes
  /// `callback(args)` in the script context.
  ///
  /// The callback receives the args as a single array. The page-side
  /// call resolves to `null` since the script-side callback runs
  /// asynchronously (Rust core's `ExposedFn` is sync + JSON-in/out;
  /// `QuickJS` dispatch is async-only).
  ///
  /// # Errors
  ///
  /// Throws an `Error` when the page has no VM handle. The promise rejects with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the function cannot be installed.
  #[js(rename = "exposeFunction")]
  pub fn expose_function<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    name: String,
    callback: ferrijs::js::Function<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Promised<impl std::future::Future<Output = ferrijs::js::Result<ferrijs::js::Value<'js>>> + 'js>> {
    let vm = self.vm.clone().ok_or_else(|| {
      throw_named(
        &ctx,
        "Error",
        "page.exposeFunction requires the script engine's VM handle (install_page)",
      )
    })?;
    let exposed = keep_exposed(&ctx, callback, Some(self.inner.backend_page_id()));
    let callback: ferridriver::events::ExposedFn =
      Arc::new(move |args| Box::pin(call_exposed(vm.clone(), exposed.clone(), None, args)));
    let inner = self.inner.clone();
    Ok(ferrijs::js::Promised::from(async move {
      let exposed = inner.expose_callback(&name, callback).await.into_js_with(&ctx)?;
      screencast::disposable_to_js(&ctx, exposed)
    }))
  }

  /// Playwright: `page.exposeBinding(name, callback)`
  /// (`packages/playwright-core/src/client/page.ts`).
  /// Like [`Self::expose_function`], but the callback receives a
  /// `BindingSource` object (the live `{ context, page, frame }`) as its
  /// first argument, then the spread page-side call arguments.
  ///
  /// # Errors
  ///
  /// Throws an `Error` when the page has no VM handle. The promise rejects with the core failure (`TimeoutError`,
  /// `TargetClosedError` or `FerriError`) when the binding cannot be installed.
  #[js(rename = "exposeBinding")]
  pub fn expose_binding<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    name: String,
    callback: ferrijs::js::Function<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Promised<impl std::future::Future<Output = ferrijs::js::Result<ferrijs::js::Value<'js>>> + 'js>> {
    let vm = self.vm.clone().ok_or_else(|| {
      throw_named(
        &ctx,
        "Error",
        "page.exposeBinding requires the script engine's VM handle (install_page)",
      )
    })?;
    let exposed = keep_exposed(&ctx, callback, Some(self.inner.backend_page_id()));
    let binding: ferridriver::ExposedBinding =
      Arc::new(move |source, args| Box::pin(call_exposed(vm.clone(), exposed.clone(), Some(source), args)));
    let inner = self.inner.clone();
    Ok(ferrijs::js::Promised::from(async move {
      let exposed = inner.add_binding(&name, binding).await.into_js_with(&ctx)?;
      screencast::disposable_to_js(&ctx, exposed)
    }))
  }

  /// ferridriver-specific (NOT Playwright): `startScreencast(quality,
  /// maxWidth, maxHeight, callback)`. Callback receives `{ frame:
  /// Uint8Array, timestamp: number }` per frame. Backed by CDP
  /// `Page.startScreencast`; no Playwright client equivalent.
  ///
  /// # Errors
  ///
  /// The promise rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the
  /// screencast cannot start.
  #[js(rename = "startScreencast")]
  #[must_use]
  pub fn start_screencast<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    quality: u8,
    max_width: u32,
    max_height: u32,
    callback: ferrijs::js::Function<'js>,
  ) -> ferrijs::js::Promised<impl std::future::Future<Output = ferrijs::js::Result<()>> + 'js> {
    self.start_screencast_impl(ctx, quality, max_width, max_height, callback)
  }

  /// ferridriver-specific (NOT Playwright): stop the screencast
  /// started by `startScreencast`. Clears the persisted frame callback
  /// (ending the frame pump) so it doesn't outlive the screencast in
  /// the session VM's registry.
  ///
  /// # Errors
  ///
  /// Rejects with the core failure (`TimeoutError`, `TargetClosedError` or `FerriError`) when the screencast cannot
  /// be stopped.
  #[js(rename = "stopScreencast")]
  pub async fn stop_screencast(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move {
        self.inner.stop_screencast().await.into_js_with(&ctx)?;
        Ok(())
      })
      .await
  }
}
}
