//! Page-event plumbing: listeners, and event → live JS object conversion.

use crate::bindings::listeners::{self, Emitter, Mode};

use ferridriver::Page;

use crate::bindings::convert::FerriResultCtxExt;

/// Lift a core [`ferridriver::events::PageEvent`] into the live class
/// instance Playwright hands to listeners: `ConsoleMessage`, `Request`,
/// `Response`, `WebSocket`, `Dialog`, `FileChooser`, `Download`, a live
/// `Frame` for the frame events, the `Page` itself for `load` /
/// `domcontentloaded` / `close`, and a native JS `Error` for
/// `pageerror`. Mirrors the NAPI binding's `live_event_arg`; shared by
/// the `page.on` event pump and `waitForEvent`.
pub(crate) fn page_event_to_js<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  page: &Page,
  ev: ferridriver::events::PageEvent,
) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
  use ferridriver::events::PageEvent;
  use ferrijs::js::Class;
  use ferrijs::js::IntoJs;
  match ev {
    PageEvent::Console(m) => {
      Class::instance(ctx.clone(), crate::bindings::console_message::ConsoleMessageJs::new(m))?.into_js(ctx)
    },
    PageEvent::Request(r) | PageEvent::RequestFinished(r) | PageEvent::RequestFailed(r) => {
      crate::bindings::identity::RequestObject {
        request: r,
        page: Some(page.clone()),
      }
      .into_js(ctx)
    },
    PageEvent::Response(r) => crate::bindings::identity::ResponseObject {
      response: r,
      page: Some(page.clone()),
    }
    .into_js(ctx),
    PageEvent::WebSocket(ws) => crate::bindings::identity::socket_object(ctx, ws)?.into_js(ctx),
    PageEvent::Dialog(d) | PageEvent::DialogClosed(d) => crate::bindings::identity::dialog_object(ctx, d)?.into_js(ctx),
    PageEvent::FileChooser(fc) => {
      Class::instance(ctx.clone(), crate::bindings::file_chooser::FileChooserJs::new(fc))?.into_js(ctx)
    },
    PageEvent::Download(d) => Class::instance(ctx.clone(), crate::bindings::download::DownloadJs::new(d))?.into_js(ctx),
    PageEvent::PageError(err) => crate::bindings::web_error::build_native_error(ctx, err.error()),
    PageEvent::FrameAttached(info)
    | PageEvent::FrameNavigated(info)
    | PageEvent::FrameNavigatedWithinDocument(info) => {
      crate::bindings::identity::frame_object(ctx, page.frame_for_id(&info.frame_id))?.into_js(ctx)
    },
    PageEvent::FrameDetached { frame_id } => {
      crate::bindings::identity::frame_object(ctx, page.frame_for_id(&frame_id))?.into_js(ctx)
    },
    PageEvent::Load | PageEvent::DomContentLoaded | PageEvent::Close | PageEvent::Crash => {
      crate::bindings::identity::page_object(ctx, page.clone())?.into_js(ctx)
    },
    PageEvent::Popup(popup) => crate::bindings::identity::page_object(ctx, popup)?.into_js(ctx),
    PageEvent::Worker(worker) => crate::bindings::identity::worker_object(ctx, worker)?.into_js(ctx),
  }
}

/// ECMAScript `ToBoolean` for a predicate's return value.
pub(crate) fn js_truthy(v: &ferrijs::js::Value<'_>) -> bool {
  if v.is_undefined() || v.is_null() {
    return false;
  }
  if let Some(b) = v.as_bool() {
    return b;
  }
  if let Some(i) = v.as_int() {
    return i != 0;
  }
  if let Some(f) = v.as_float() {
    return f != 0.0 && !f.is_nan();
  }
  if let Some(s) = v.as_string() {
    return !s.to_string().unwrap_or_default().is_empty();
  }
  true
}

/// Call a JS predicate and resolve `boolean | Promise<boolean>`.
pub(crate) async fn call_predicate_truthy<'js>(
  pred: &ferrijs::js::Function<'js>,
  arg: impl ferrijs::js::IntoJs<'js>,
  ctx: &ferrijs::js::Ctx<'js>,
) -> ferrijs::js::Result<bool> {
  let arg = arg.into_js(ctx)?;
  let mp: ferrijs::js::MaybePromise<'js> = pred.call((arg,))?;
  let v: ferrijs::js::Value<'js> = mp.into_future().await?;
  Ok(js_truthy(&v))
}

/// Run a URL wait whose condition is `url`: a glob, a `RegExp`, a
/// `URLPattern`, or the caller's `(url: URL) => boolean | Promise<boolean>`.
pub(crate) async fn wait_for_url_condition<'js, W, F>(
  ctx: &ferrijs::js::Ctx<'js>,
  url: &ferrijs::js::Value<'js>,
  wait: W,
) -> ferrijs::js::Result<()>
where
  W: FnOnce(ferridriver::url_matcher::UrlCondition) -> F,
  F: std::future::Future<Output = ferridriver::error::Result<()>>,
{
  let Some(predicate) = super::options::url_predicate(ctx, url)? else {
    let matcher = super::url_value_to_matcher(ctx, url)?;
    return wait(matcher.into()).await.into_js_with(ctx);
  };
  asking_url_predicate(ctx, &predicate, wait).await?.into_js_with(ctx)
}

/// Run a `wait` that asks `predicate` about URLs. It asks through a channel,
/// and this future answers on the script's own thread while the wait runs,
/// so the predicate is called like any other callback in the script's turn.
/// What it throws rejects the wait as it was thrown.
pub(crate) async fn asking_url_predicate<'js, W, F, T, E>(
  ctx: &ferrijs::js::Ctx<'js>,
  predicate: &ferrijs::js::Function<'js>,
  wait: W,
) -> ferrijs::js::Result<Result<T, E>>
where
  W: FnOnce(ferridriver::url_matcher::UrlCondition) -> F,
  F: std::future::Future<Output = Result<T, E>>,
{
  use ferridriver::error::FerriError;
  type Question = (String, tokio::sync::oneshot::Sender<ferridriver::error::Result<bool>>);

  let (asks, mut questions) = tokio::sync::mpsc::unbounded_channel::<Question>();
  let condition = ferridriver::url_matcher::UrlCondition::predicate(move |url| {
    let asks = asks.clone();
    async move {
      let gone = || FerriError::backend("the script stopped answering its URL predicate");
      let (answer, answered) = tokio::sync::oneshot::channel();
      asks.send((url, answer)).map_err(|_| gone())?;
      answered.await.map_err(|_| gone())?
    }
  });
  let thrown: std::cell::RefCell<Option<ferrijs::js::Value<'js>>> = std::cell::RefCell::new(None);
  let answering = async {
    while let Some((url, answer)) = questions.recv().await {
      let asked = async {
        let url_ctor: ferrijs::js::Constructor<'js> = ctx.globals().get("URL")?;
        let url_obj: ferrijs::js::Value<'js> = url_ctor.construct((url,))?;
        call_predicate_truthy(predicate, url_obj, ctx).await
      };
      let reply = match asked.await {
        Ok(matched) => Ok(matched),
        Err(ferrijs::js::Error::Exception) => {
          *thrown.borrow_mut() = Some(ctx.catch());
          Err(FerriError::backend("the URL predicate threw"))
        },
        Err(error) => Err(FerriError::backend(format!("the URL predicate failed: {error}"))),
      };
      let _ = answer.send(reply);
    }
  };
  let waited = {
    let waiting = wait(condition);
    tokio::pin!(answering, waiting);
    tokio::select! {
      biased;
      waited = &mut waiting => waited,
      () = &mut answering => waiting.await,
    }
  };
  match (&waited, thrown.into_inner()) {
    (Err(_), Some(exception)) => Err(ctx.throw(exception)),
    _ => Ok(waited),
  }
}

impl super::PageJs {
  fn emitter(&self) -> Emitter {
    Emitter::Page(self.inner.backend_page_id())
  }

  pub(super) fn off_impl<'js>(
    &self,
    ctx: &ferrijs::js::Ctx<'js>,
    event: &str,
    listener: Option<&ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    listeners::off(
      ctx,
      &self.emitter(),
      event,
      listener.and_then(ferrijs::js::Value::as_function),
    )
  }

  /// Shared core for `page.on` / `page.once` / `prependListener` / `prependOnceListener`.
  pub(super) fn register_listener<'js>(
    &self,
    ctx: &ferrijs::js::Ctx<'js>,
    event: &str,
    listener: ferrijs::js::Function<'js>,
    once: bool,
    front: bool,
  ) {
    let page = self.inner.clone();
    let mode = Mode { once, front };
    listeners::listen(ctx, self.emitter(), event, listener, mode, |event, delivery| {
      let of = page.clone();
      let callback = move |happened: ferridriver::events::PageEvent| {
        let page = of.clone();
        delivery.send(move |ctx| Ok(vec![super::page_event_to_js(ctx, &page, happened)?]));
      };
      let id = match (once, front) {
        (false, false) => page.on(event, callback),
        (true, false) => page.once(event, callback),
        (false, true) => page.prepend_listener(event, callback),
        (true, true) => page.prepend_once_listener(event, callback),
      };
      Box::new(move || page.off(id))
    });
  }

  pub(super) fn listeners_impl<'js>(
    &self,
    ctx: &ferrijs::js::Ctx<'js>,
    event: &str,
  ) -> ferrijs::js::Result<Vec<ferrijs::js::Value<'js>>> {
    listeners::listeners(ctx, &self.emitter(), event)
  }

  pub(super) fn remove_all_listeners_impl<'js>(
    this: ferrijs::js::This<ferrijs::js::Class<'js, Self>>,
    ctx: &ferrijs::js::Ctx<'js>,
    event: Option<&str>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    let emitter = {
      let page = this.0.borrow();
      let emitter = page.emitter();
      listeners::remove_all(ctx, &emitter, event);
      match event {
        Some(event) => page.inner.remove_listeners_named(event),
        None => page.inner.remove_all_listeners(),
      }
      emitter
    };
    match options.0.filter(|v| !v.is_undefined() && !v.is_null()) {
      Some(options) => listeners::quiesce(ctx, &emitter, event, &options),
      None => Ok(this.0.into_value()),
    }
  }

  pub(super) fn console_messages_impl<'js>(
    &self,
    ctx: &ferrijs::js::Ctx<'js>,
    options: &ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<Vec<ferrijs::js::Value<'js>>> {
    let filter = ferridriver::observed::ObservedFilter::parse(super::opt_str_field(options, "filter")?.as_deref());
    let msgs = self.inner.console_messages(filter);
    let mut out = Vec::with_capacity(msgs.len());
    for m in msgs {
      let instance =
        ferrijs::js::Class::instance(ctx.clone(), crate::bindings::console_message::ConsoleMessageJs::new(m))?;
      out.push(ferrijs::js::IntoJs::into_js(instance, ctx)?);
    }
    Ok(out)
  }

  pub(super) fn page_errors_impl<'js>(
    &self,
    ctx: &ferrijs::js::Ctx<'js>,
    options: &ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<Vec<ferrijs::js::Value<'js>>> {
    let filter = ferridriver::observed::ObservedFilter::parse(super::opt_str_field(options, "filter")?.as_deref());
    let errs = self.inner.page_errors(filter);
    let mut out = Vec::with_capacity(errs.len());
    for e in errs {
      out.push(crate::bindings::web_error::build_native_error(ctx, e.error())?);
    }
    Ok(out)
  }
}
