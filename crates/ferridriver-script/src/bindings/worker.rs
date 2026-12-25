//! `WorkerJs`: a dedicated web worker of a page. Playwright `class Worker`.

use ferrijs::js::{Ctx, Opt, Value};

use crate::bindings::convert::FerriResultCtxExt;
use crate::bindings::listeners::{self, Emitter, Mode, ObjectId};

/// What a listener of `event` is given.
fn worker_event_to_js<'js>(ctx: &Ctx<'js>, event: ferridriver::worker::WorkerEvent) -> ferrijs::js::Result<Value<'js>> {
  match event {
    ferridriver::worker::WorkerEvent::Close(worker) => {
      ferrijs::js::IntoJs::into_js(crate::bindings::identity::worker_object(ctx, worker)?, ctx)
    },
    ferridriver::worker::WorkerEvent::Console(message) => ferrijs::js::IntoJs::into_js(
      ferrijs::js::Class::instance(
        ctx.clone(),
        crate::bindings::console_message::ConsoleMessageJs::new(message),
      )?,
      ctx,
    ),
  }
}

#[ferrijs::class(rename = "Worker")]
pub struct WorkerJs {
  inner: ferridriver::worker::Worker,
  id: ObjectId,
}

impl WorkerJs {
  #[must_use]
  pub(crate) fn new(inner: ferridriver::worker::Worker) -> Self {
    Self {
      inner,
      id: ObjectId::next(),
    }
  }

  fn register<'js>(&self, ctx: &Ctx<'js>, event: String, handler: ferrijs::js::Function<'js>, once: bool, front: bool) {
    let worker = self.inner.clone();
    let mode = Mode { once, front };
    listeners::listen(
      ctx,
      Emitter::Worker(self.id),
      event,
      handler,
      mode,
      |event, delivery| {
        let callback = move |happened: ferridriver::worker::WorkerEvent| {
          delivery.send(move |ctx| Ok(vec![worker_event_to_js(ctx, happened)?]));
        };
        let id = match (once, front) {
          (true, _) => worker.events().once(event, callback),
          (false, true) => worker.events().prepend(event, callback),
          (false, false) => worker.events().on(event, callback),
        };
        Box::new(move || worker.events().off(id))
      },
    );
  }
}

#[ferrijs::methods]
impl WorkerJs {
  /// Playwright: `worker.url(): string`.
  #[js(rename = "url")]
  #[must_use]
  pub fn url(&self) -> String {
    self.inner.url().to_string()
  }

  /// Playwright: `worker.on('close' | 'console', listener)`.
  #[js(rename = "on")]
  pub fn on<'js>(
    this: ferrijs::js::This<ferrijs::js::Class<'js, Self>>,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine hands a method its `Ctx` by value"
    )]
    ctx: Ctx<'js>,
    event: String,
    handler: ferrijs::js::Function<'js>,
  ) -> ferrijs::js::Class<'js, Self> {
    this.0.borrow().register(&ctx, event, handler, false, false);
    this.0
  }

  /// Node's `addListener`, an alias of `on`.
  ///
  /// # Errors
  ///
  /// Throws when the page callback registry is missing from this context.
  #[js(rename = "addListener")]
  pub fn add_listener<'js>(
    this: ferrijs::js::This<ferrijs::js::Class<'js, Self>>,
    ctx: Ctx<'js>,
    event: String,
    handler: ferrijs::js::Function<'js>,
  ) -> ferrijs::js::Class<'js, Self> {
    Self::on(this, ctx, event, handler)
  }

  /// `on`, called before the listeners already there.
  #[js(rename = "prependListener")]
  pub fn prepend_listener<'js>(
    this: ferrijs::js::This<ferrijs::js::Class<'js, Self>>,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine hands a method its `Ctx` by value"
    )]
    ctx: Ctx<'js>,
    event: String,
    handler: ferrijs::js::Function<'js>,
  ) -> ferrijs::js::Class<'js, Self> {
    this.0.borrow().register(&ctx, event, handler, false, true);
    this.0
  }

  /// One-shot `on`.
  #[js(rename = "once")]
  pub fn once<'js>(
    this: ferrijs::js::This<ferrijs::js::Class<'js, Self>>,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine hands a method its `Ctx` by value"
    )]
    ctx: Ctx<'js>,
    event: String,
    handler: ferrijs::js::Function<'js>,
  ) -> ferrijs::js::Class<'js, Self> {
    this.0.borrow().register(&ctx, event, handler, true, false);
    this.0
  }

  /// Remove `handler` from `event`, or every listener of `event`
  /// registered through this worker.
  ///
  /// # Errors
  ///
  /// Throws when the page callback registry is missing or a saved listener cannot be restored into
  /// this context.
  #[js(rename = "off")]
  pub fn off<'js>(
    this: ferrijs::js::This<ferrijs::js::Class<'js, Self>>,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine hands a method its `Ctx` by value"
    )]
    ctx: Ctx<'js>,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine extracts JS arguments by value; a `&T` parameter would mean a borrowed class instance"
    )]
    event: String,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine extracts JS arguments by value; a `&T` parameter would mean a borrowed class instance"
    )]
    handler: Opt<ferrijs::js::Function<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Class<'js, Self>> {
    listeners::off(&ctx, &Emitter::Worker(this.0.borrow().id), &event, handler.0.as_ref())?;
    Ok(this.0)
  }

  /// Node's `removeListener`, an alias of `off`.
  ///
  /// # Errors
  ///
  /// Throws when the page callback registry is missing or a saved listener cannot be restored into
  /// this context.
  #[js(rename = "removeListener")]
  pub fn remove_listener<'js>(
    this: ferrijs::js::This<ferrijs::js::Class<'js, Self>>,
    ctx: Ctx<'js>,
    event: String,
    handler: Opt<ferrijs::js::Function<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Class<'js, Self>> {
    Self::off(this, ctx, event, handler)
  }

  /// Playwright: `worker.evaluate(pageFunction, arg?): Promise<R>`.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` naming where a function sat in `arg`, a `TypeError` for an `arg` that
  /// cannot be serialized, or the core error when the evaluation throws or the worker is gone.
  #[js(rename = "evaluate")]
  pub async fn evaluate<'js>(
    &self,
    ctx: Ctx<'js>,
    page_function: Value<'js>,
    arg: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<Value<'js>> {
    let (source, is_function) = crate::bindings::convert::extract_page_function(&ctx, page_function)?;
    let serialized = crate::bindings::convert::quickjs_arg_to_serialized(&ctx, arg.0)?;
    let result = self
      .inner
      .evaluate_serialized(&source, serialized, is_function)
      .await
      .into_js_with(&ctx)?;
    crate::bindings::convert::serialized_value_to_quickjs(&ctx, &result)
  }

  /// Playwright: `worker.evaluateHandle(pageFunction, arg?): Promise<JSHandle>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for an `arg` that cannot be serialized, or the
  /// core error when the evaluation throws or the worker is gone.
  #[js(rename = "evaluateHandle")]
  pub async fn evaluate_handle<'js>(
    &self,
    ctx: Ctx<'js>,
    page_function: Value<'js>,
    arg: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<crate::bindings::js_handle::JSHandleJs> {
    let (source, is_function) = crate::bindings::convert::extract_page_function(&ctx, page_function)?;
    let serialized = crate::bindings::convert::quickjs_arg_to_serialized(&ctx, arg.0)?;
    let handle = self
      .inner
      .evaluate_handle_serialized(&source, serialized, is_function)
      .await
      .into_js_with(&ctx)?;
    Ok(crate::bindings::js_handle::JSHandleJs::new(handle))
  }

  /// Playwright: `worker.waitForEvent('close' | 'console',
  /// optionsOrPredicate?)`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error for an event a worker does not emit, a `TimeoutError` when it does
  /// not come in time, or when the worker closes first.
  #[js(rename = "waitForEvent")]
  #[must_use]
  pub fn wait_for_event<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: Ctx<'js>,
    event: String,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Promised<impl std::future::Future<Output = ferrijs::js::Result<Value<'js>>> + 'js> {
    // Listening from the call, before the promise is first awaited.
    let wait = self.inner.wait_for_event(event);
    let options = crate::bindings::convert::arm_now(&ctx, || crate::bindings::page::WaitOptions::parse(options));
    ferrijs::js::Promised::from(call_site.scope(async move {
      let options = options.map_err(|deferred| deferred.raise(&ctx))?;
      options.first(&ctx, wait, |event| worker_event_to_js(&ctx, event)).await
    }))
  }
}
