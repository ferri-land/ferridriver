//! `JSHandleJs`: `QuickJS` wrapper around `ferridriver::JSHandle`.
//!
//! Mirrors the NAPI surface in `crates/ferridriver-node/src/js_handle.rs`
//! and Playwright's `JSHandle` TS interface. Phase-C surface covers lifecycle
//! only — `dispose`, `isDisposed`, `asElement`. Phase D extends with
//! `evaluate`, `evaluateHandle`, `getProperties`, `getProperty`, `jsonValue`.

use ferridriver::JSHandle;

use crate::bindings::convert::FerriResultCtxExt;
use crate::bindings::convert::{extract_page_function, serialized_value_to_quickjs};

/// QuickJS-visible wrapper around a core [`JSHandle`].
///
/// Held without `Arc` because [`JSHandle`] is itself `Clone` and shares
/// its dispose flag through an internal `Arc<AtomicBool>`.
#[ferrijs::class(rename = "JSHandle")]
pub struct JSHandleJs {
  inner: JSHandle,
}

/// A handle as a script gets it: an `ElementHandle` when it holds an element or
/// another node, as Playwright's `createHandle` makes it.
pub struct HandleJs(pub JSHandle);

impl<'js> ferrijs::js::IntoJs<'js> for HandleJs {
  fn into_js(self, ctx: &ferrijs::js::Ctx<'js>) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    use ferrijs::js::Class;
    match self.0.as_element() {
      Some(element) => {
        let element = crate::bindings::element_handle::ElementHandleJs::new(element);
        Class::instance(ctx.clone(), element)?.into_js(ctx)
      },
      None => Class::instance(ctx.clone(), JSHandleJs::new(self.0))?.into_js(ctx),
    }
  }
}

impl JSHandleJs {
  #[must_use]
  pub fn new(inner: JSHandle) -> Self {
    Self { inner }
  }

  #[must_use]
  pub fn inner(&self) -> &JSHandle {
    &self.inner
  }
}

#[ferrijs::methods]
impl JSHandleJs {
  /// Playwright: `String(jsHandle)`.
  #[js(rename = "toString")]
  #[must_use]
  pub fn preview(&self) -> String {
    self.inner.preview()
  }

  /// Playwright `jsHandle.isDisposed(): boolean` — METHOD (not
  /// property): callers write `h.isDisposed()` with parens.
  #[js(rename = "isDisposed")]
  #[must_use]
  pub fn is_disposed(&self) -> bool {
    self.inner.is_disposed()
  }

  /// Release the underlying remote object. Playwright:
  /// `jsHandle.dispose(): Promise<void>`. Idempotent — calling twice
  /// short-circuits the second time.
  ///
  /// # Errors
  ///
  /// Rejects with the core error under its Playwright name, such as `TargetClosedError`, when
  /// releasing the remote object fails.
  #[js(rename = "dispose")]
  pub async fn dispose(&self, ctx: ferrijs::js::Ctx<'_>) -> ferrijs::js::Result<()> {
    self.inner.dispose().await.into_js_with(&ctx)
  }

  /// Playwright: `jsHandle.asElement(): ElementHandle | null`
  /// (`packages/playwright-core/src/client/jsHandle.ts`).
  /// Inspects the remote value and returns a fresh `ElementHandle`
  /// (sharing this handle's dispose flag) when the value is a DOM
  /// Node, otherwise `null`.
  /// Playwright: `jsHandle.asElement(): ElementHandle | null`.
  /// Explicit `null` (NOT `undefined`) — the engine maps `Option::None` to
  /// JS `undefined`, so we hand back a JS Value carrying a real `null`.
  ///
  /// # Errors
  ///
  /// Throws when the engine cannot create the `ElementHandle` object.
  #[js(rename = "asElement")]
  pub fn as_element<'js>(&self, ctx: ferrijs::js::Ctx<'js>) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    use ferrijs::js::Class;
    use ferrijs::js::IntoJs;
    use ferrijs::js::Value;
    match self.inner.as_element() {
      Some(e) => {
        let wrapper = crate::bindings::element_handle::ElementHandleJs::new(e);
        let inst = Class::instance(ctx.clone(), wrapper)?;
        inst.into_js(&ctx)
      },
      None => Ok(Value::new_null(ctx)),
    }
  }

  /// Playwright: `jsHandle.jsonValue(): Promise<T>`. Rich types
  /// (`Date` / `RegExp` / `BigInt` / `URL` / `Error` / typed arrays /
  /// `NaN` / `±Infinity` / `undefined` / `-0`) arrive as native JS —
  /// matches Playwright's `parseSerializedValue` at
  /// `packages/playwright-core/src/protocol/serializers.ts`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error under its Playwright name, such as `TargetClosedError`, when
  /// reading the value fails.
  #[js(rename = "jsonValue")]
  pub async fn json_value<'js>(&self, ctx: ferrijs::js::Ctx<'js>) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    let v = self.inner.json_value().await.into_js_with(&ctx)?;
    serialized_value_to_quickjs(&ctx, &v)
  }

  /// Playwright: `jsHandle.getProperty(propertyName): Promise<JSHandle>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error under its Playwright name, such as `TargetClosedError`, when
  /// reading the property fails.
  #[js(rename = "getProperty")]
  pub async fn get_property(&self, ctx: ferrijs::js::Ctx<'_>, name: String) -> ferrijs::js::Result<HandleJs> {
    let h = self.inner.get_property(&name).await.into_js_with(&ctx)?;
    Ok(HandleJs(h))
  }

  /// Playwright: `jsHandle.getProperties(): Promise<Map<string, JSHandle>>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error under its Playwright name, such as `TargetClosedError`, when
  /// reading the properties fails.
  #[js(rename = "getProperties")]
  pub async fn get_properties<'js>(&self, ctx: ferrijs::js::Ctx<'js>) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    let pairs = self.inner.get_properties().await.into_js_with(&ctx)?;
    let map: ferrijs::js::Constructor<'js> = ctx.globals().get("Map")?;
    let map: ferrijs::js::Object<'js> = map.construct(())?;
    let set: ferrijs::js::Function<'js> = map.get("set")?;
    for (name, handle) in pairs {
      set.call::<_, ferrijs::js::Value<'js>>((ferrijs::js::This(map.clone()), name, HandleJs(handle)))?;
    }
    Ok(map.into_value())
  }

  /// Playwright: `jsHandle.evaluate(pageFunction, arg?): Promise<R>`.
  /// `pageFunction` accepts a string or a JS function — matches
  /// Playwright's `String(pageFunction)` + `typeof fn === 'function'`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `arg` is cyclic, nested too deeply or out of range, an `Error`
  /// when `arg` holds a function and `options.exposeFunctions` is unset, and with the core error
  /// when the page function throws or the page is gone.
  #[js(rename = "evaluate")]
  pub async fn evaluate<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    page_function: ferrijs::js::Value<'js>,
    arg: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    let (source, is_fn) = extract_page_function(&ctx, page_function)?;
    let serialized = crate::bindings::convert::quickjs_arg_with_functions(
      &ctx,
      arg.0,
      crate::bindings::convert::ArgFunctions::from_options(
        options.0.as_ref(),
        self.inner.page().map(ferridriver::Page::backend_page_id),
      )?,
    )?;
    let result = self
      .inner
      .evaluate_serialized(&source, serialized, is_fn)
      .await
      .into_js_with(&ctx)?;
    serialized_value_to_quickjs(&ctx, &result)
  }

  /// Playwright: `jsHandle.evaluateHandle(pageFunction, arg?): Promise<JSHandle>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `arg` is cyclic, nested too deeply or out of range, an `Error`
  /// when `arg` holds a function and `options.exposeFunctions` is unset, and with the core error
  /// when the page function throws or the page is gone.
  #[js(rename = "evaluateHandle")]
  pub async fn evaluate_handle<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    page_function: ferrijs::js::Value<'js>,
    arg: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<HandleJs> {
    let (source, is_fn) = extract_page_function(&ctx, page_function)?;
    let serialized = crate::bindings::convert::quickjs_arg_with_functions(
      &ctx,
      arg.0,
      crate::bindings::convert::ArgFunctions::from_options(
        options.0.as_ref(),
        self.inner.page().map(ferridriver::Page::backend_page_id),
      )?,
    )?;
    let handle = self
      .inner
      .evaluate_handle_serialized(&source, serialized, is_fn)
      .await
      .into_js_with(&ctx)?;
    Ok(HandleJs(handle))
  }
}
