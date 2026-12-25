//! Playwright's `signal` option on every binding method that takes an option
//! bag.
//!
//! The signal among a call's arguments becomes the
//! [`ferridriver::abort::AbortSignal`] that [`crate::bindings::CallSite`] runs
//! the call under. The `AbortError` it may reject with gets the signal's own
//! reason for its `cause`, unchanged, which only the realm can keep.

use ferrijs::host::Saved;
use ferrijs::js::{CallSignal, Ctx, FromParam as _, Function, IntoJs as _, Object, ParamsAccessor, Value};
use rustc_hash::FxHashMap;

/// What the signals of failing calls fired with, by the id of the core's signal,
/// until the failure is thrown.
#[derive(Default)]
struct Reasons(FxHashMap<u64, Saved<Value<'static>>>);

fn keep<'js>(ctx: &Ctx<'js>, signal: &ferridriver::abort::AbortSignal, reason: Value<'js>) {
  let reason = Saved::save(ctx, reason);
  ferrijs::host::with_or_default(ctx, |reasons: &mut Reasons| reasons.0.insert(signal.id(), reason));
}

/// The reason to give as the `cause` of what `signal` stopped.
pub(crate) fn reason<'js>(ctx: &Ctx<'js>, signal: u64) -> Option<Value<'js>> {
  let kept = ferrijs::host::with(ctx, |reasons: &mut Reasons| reasons.0.remove(&signal))??;
  kept.restore(ctx).ok()
}

/// The signal the call was passed, for the core to stop it by.
pub(crate) fn of_call(
  params: &mut ParamsAccessor<'_, '_>,
) -> ferrijs::js::Result<Option<ferridriver::abort::AbortSignal>> {
  let CallSignal(signal) = CallSignal::from_param(params)?;
  let ctx = params.ctx();
  let signal = signal.into_js(ctx)?;
  signal.as_object().map(|signal| follow(ctx, signal)).transpose()
}

/// What an in-flight call fails with: an `Error` reason's message, any
/// other reason as a string.
fn reason_text(reason: &Value<'_>) -> String {
  if let Some(error) = reason.as_object()
    && let Ok(Some(message)) = error.get::<_, Option<String>>("message")
  {
    return message;
  }
  reason
    .clone()
    .get::<ferrijs::js::Coerced<String>>()
    .map_or_else(|_| ferridriver::abort::ABORTED.to_string(), |text| text.0)
}

fn follow<'js>(ctx: &Ctx<'js>, signal: &Object<'js>) -> ferrijs::js::Result<ferridriver::abort::AbortSignal> {
  if signal.get::<_, bool>("aborted")? {
    let reason: Value<'js> = signal.get("reason")?;
    let core = ferridriver::abort::AbortSignal::refused(reason_text(&reason));
    keep(ctx, &core, reason);
    return Ok(core);
  }
  let core = ferridriver::abort::AbortSignal::new();
  let stopped = core.clone();
  let listener = Function::new(ctx.clone(), move |this: ferrijs::js::This<Object<'_>>| {
    // The call is long over: nobody is left to be told.
    if !stopped.is_followed() {
      return Ok(());
    }
    let reason: Value<'_> = this.0.get("reason")?;
    let text = reason_text(&reason);
    keep(this.0.ctx(), &stopped, reason);
    stopped.abort(text);
    ferrijs::js::Result::Ok(())
  })?;
  let options = Object::new(ctx.clone())?;
  options.set("once", true)?;
  let add: Function<'js> = signal.get("addEventListener")?;
  add.call::<_, ()>((ferrijs::js::This(signal.clone()), "abort", listener, options))?;
  Ok(core)
}

/// Let the methods of every class whose calls take an option bag find a signal
/// there.
///
/// # Errors
///
/// When the engine is out of memory.
pub fn install(ctx: &Ctx<'_>) -> ferrijs::js::Result<()> {
  CallSignal::prepare::<crate::bindings::PageJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::FrameJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::LocatorJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::BrowserContextJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::BrowserJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::KeyboardJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::MouseJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::page::TouchscreenJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::JSHandleJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::ElementHandleJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::RouteJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::WebSocketJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::worker::WorkerJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::DownloadJs>(ctx)?;
  CallSignal::prepare::<crate::bindings::cdp_session::CdpSessionJs>(ctx)?;
  Ok(())
}
