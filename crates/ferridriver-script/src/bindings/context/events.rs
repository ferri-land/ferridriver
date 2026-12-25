//! Context-level event emitter and `waitForEvent` helpers.

use std::sync::Arc;

use ferrijs::js::{Class, Ctx, Opt, This, Value};

use super::BrowserContextJs;
use crate::bindings::listeners::{self, Emitter, Mode};

/// Lift a context event into the live class instance Playwright hands a
/// listener — the same mapping `waitForEvent` performs.
pub(super) fn context_event_to_js<'js>(
  ctx: &Ctx<'js>,
  event: ferridriver::events::ContextEvent,
) -> ferrijs::js::Result<Value<'js>> {
  use ferridriver::events::ContextEvent;
  use ferrijs::js::IntoJs;
  match event {
    ContextEvent::Dialog(d) | ContextEvent::DialogClosed(d) => {
      crate::bindings::identity::dialog_object(ctx, d)?.into_js(ctx)
    },
    ContextEvent::WebError(err) => {
      Class::instance(ctx.clone(), crate::bindings::web_error::WebErrorJs::new(err))?.into_js(ctx)
    },
    ContextEvent::Download(d) => {
      Class::instance(ctx.clone(), crate::bindings::download::DownloadJs::new(d))?.into_js(ctx)
    },
    ContextEvent::FrameAttached { page, frame_id }
    | ContextEvent::FrameDetached { page, frame_id }
    | ContextEvent::FrameNavigated { page, frame_id } => {
      crate::bindings::identity::frame_object(ctx, page.frame_for_id(&frame_id))?.into_js(ctx)
    },
    ContextEvent::Page(page) | ContextEvent::PageClose(page) | ContextEvent::PageLoad(page) => {
      crate::bindings::identity::page_object(ctx, page)?.into_js(ctx)
    },
    ContextEvent::Console(message) => Class::instance(
      ctx.clone(),
      crate::bindings::console_message::ConsoleMessageJs::new(message),
    )?
    .into_js(ctx),
    ContextEvent::Request { page, request }
    | ContextEvent::RequestFinished { page, request }
    | ContextEvent::RequestFailed { page, request } => crate::bindings::identity::RequestObject {
      request,
      page: Some(page),
    }
    .into_js(ctx),
    ContextEvent::Response { page, response } => crate::bindings::identity::ResponseObject {
      response,
      page: Some(page),
    }
    .into_js(ctx),
    ContextEvent::ServiceWorker(worker) => crate::bindings::identity::worker_object(ctx, worker)?.into_js(ctx),
    ContextEvent::Close(context) => crate::bindings::identity::context_object(ctx, context)?.into_js(ctx),
  }
}

impl BrowserContextJs {
  fn emitter(&self) -> Emitter {
    Emitter::Context(self.inner.name().to_string())
  }

  /// Shared core for `on`, `once` and their `prepend` variants.
  pub(super) fn register_listener<'js>(
    &self,
    ctx: &Ctx<'js>,
    event: &str,
    listener: ferrijs::js::Function<'js>,
    once: bool,
    front: bool,
  ) {
    let context = Arc::clone(&self.inner);
    let mode = Mode { once, front };
    listeners::listen(ctx, self.emitter(), event, listener, mode, |event, delivery| {
      let callback = move |happened: ferridriver::events::ContextEvent| {
        delivery.send(move |ctx| Ok(vec![context_event_to_js(ctx, happened)?]));
      };
      let id = match (once, front) {
        (false, false) => context.on(event, callback),
        (true, false) => context.once(event, callback),
        (false, true) => context.prepend_listener(event, callback),
        (true, true) => context.prepend_once_listener(event, callback),
      };
      Box::new(move || context.off(id))
    });
  }

  pub(super) fn off_impl<'js>(
    &self,
    ctx: &Ctx<'js>,
    event: &str,
    listener: Option<&Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    listeners::off(ctx, &self.emitter(), event, listener.and_then(Value::as_function))
  }

  pub(super) fn remove_all_listeners_impl<'js>(
    this: This<Class<'js, Self>>,
    ctx: &Ctx<'js>,
    event: Option<&str>,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<Value<'js>> {
    let emitter = this.0.borrow().emitter();
    listeners::remove_all(ctx, &emitter, event);
    match options.0.filter(|v| !v.is_undefined() && !v.is_null()) {
      Some(options) => listeners::quiesce(ctx, &emitter, event, &options),
      None => Ok(this.0.into_value()),
    }
  }

  pub(super) fn listeners_impl<'js>(&self, ctx: &Ctx<'js>, event: &str) -> ferrijs::js::Result<Vec<Value<'js>>> {
    listeners::listeners(ctx, &self.emitter(), event)
  }

  pub(super) fn wait_for_event_impl<'js>(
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
      options
        .first(&ctx, wait, |event| context_event_to_js(&ctx, event))
        .await
    }))
  }
}
