//! The JS listeners of every object that emits events, and the pump that calls
//! them.
//!
//! ## VM re-entry
//!
//! Core events fire on backend threads, at any point of the script's own run.
//! Code outside an `execute` reaches the VM in one of two ways:
//!
//! 1. **A `ctx.spawn` pump** (this module, sidecars, screencast frames), for a
//!    long-lived loop. Its future lives on the runtime's own scheduler, which
//!    only the session's VM event loop polls, so it runs on the interpreter
//!    thread, between runs and while a run is parked on a host await.
//! 2. **A `VmHandle` job** (route handlers, exposed functions, runs
//!    themselves), for one call from another task. `vm_with!` hands the closure
//!    to the event loop. Never `async_with!` against a session runtime: its
//!    transient future takes the scheduler's only waker slot and dies with it,
//!    and later wake-ups are lost.
//!
//! A backend thread never touches a `Ctx` or a `Persistent` itself: it may only
//! send.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ferrijs::js::{Ctx, Function, Rest, Value};
use rustc_hash::FxHashMap;
use tokio::sync::{mpsc, oneshot};

use super::convert::throw_named;
use super::page::SavedCallback;
use super::page::callbacks::RouteOwner;

/// Events one stream holds before it drops the newest: a page can emit faster
/// than a busy VM listens.
const CAPACITY: usize = 2048;

/// The event a failed listener or route handler is told by.
const ERROR: &str = "error";

/// What the listeners are on. Objects are minted freely for one page or
/// context, so those go by what the core knows them by.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Emitter {
  Page(usize),
  Context(String),
  Debugger(String),
  Browser(Arc<ferridriver::Browser>),
  Worker(ObjectId),
  Socket(ObjectId),
  SocketRoute(RouteOwner),
  Cdp(ObjectId),
  Android(ObjectId),
}

/// Events queue per kind of emitter, so a storm of one, as CDP's can be, does
/// not push out the events of another. A context hears of a request before its
/// page does, so the two share one.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Stream {
  Page,
  Browser,
  Worker,
  Socket,
  SocketRoute,
  Cdp,
}

impl Emitter {
  fn stream(&self) -> Stream {
    match self {
      Self::Page(_) | Self::Context(_) | Self::Debugger(_) => Stream::Page,
      Self::Browser(_) | Self::Android(_) => Stream::Browser,
      Self::Worker(_) => Stream::Worker,
      Self::Socket(_) => Stream::Socket,
      Self::SocketRoute(_) => Stream::SocketRoute,
      Self::Cdp(_) => Stream::Cdp,
    }
  }
}

/// Tells apart emitters that have one JS object each.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ObjectId(u64);

impl ObjectId {
  pub(crate) fn next() -> Self {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    Self(NEXT.fetch_add(1, Ordering::Relaxed))
  }
}

/// How a listener is added: `on`, `once`, and their `prepend` variants.
#[derive(Clone, Copy, Default)]
pub(crate) struct Mode {
  pub(crate) once: bool,
  pub(crate) front: bool,
}

/// Takes the listener off its core emitter.
pub(crate) type Detach = Box<dyn FnOnce()>;

type Arguments = Box<dyn for<'js> FnOnce(&Ctx<'js>) -> ferrijs::js::Result<Vec<Value<'js>>> + Send>;

enum Message {
  Event {
    id: u64,
    arguments: Arguments,
  },
  /// Answered when the pump reaches it, which is after everything before it.
  Drain(oneshot::Sender<()>),
}

/// Sends the events of one listener to the pump, from any thread.
#[derive(Clone)]
pub(crate) struct Delivery {
  id: u64,
  stream: Stream,
  pump: mpsc::Sender<Message>,
}

impl Delivery {
  /// Call the listener with what `arguments` builds in the VM.
  pub(crate) fn send(
    &self,
    arguments: impl for<'js> FnOnce(&Ctx<'js>) -> ferrijs::js::Result<Vec<Value<'js>>> + Send + 'static,
  ) {
    let message = Message::Event {
      id: self.id,
      arguments: Box::new(arguments),
    };
    if let Err(mpsc::error::TrySendError::Full(_)) = self.pump.try_send(message) {
      tracing::warn!(stream = ?self.stream, capacity = CAPACITY, "too many events are waiting for a listener; dropping one");
    }
  }
}

struct Listener {
  id: u64,
  emitter: Emitter,
  event: String,
  once: bool,
  callback: SavedCallback,
  detach: Detach,
}

/// A promise a listener returned, until it settles.
struct Pending {
  id: u64,
  emitter: Emitter,
  event: String,
  /// Its rejection is nobody's concern: `removeAllListeners` said so.
  ignored: bool,
  /// Dropped, and so woken, when it settles; told what it rejected with.
  waiting: Vec<oneshot::Sender<ferrijs::host::Saved<Value<'static>>>>,
}

#[derive(Default)]
struct Registry {
  next_id: u64,
  /// In the order they are called.
  listeners: Vec<Listener>,
  pending: Vec<Pending>,
  pumps: FxHashMap<Stream, mpsc::Sender<Message>>,
}

impl Registry {
  fn mint(&mut self) -> u64 {
    self.next_id += 1;
    self.next_id
  }
}

fn with_registry<R>(ctx: &Ctx<'_>, f: impl FnOnce(&mut Registry) -> R) -> R {
  ferrijs::host::with_or_default(ctx, f)
}

fn pump(ctx: &Ctx<'_>, stream: Stream) -> mpsc::Sender<Message> {
  if let Some(pump) = with_registry(ctx, |r| r.pumps.get(&stream).cloned()) {
    return pump;
  }
  let (sender, mut messages) = mpsc::channel(CAPACITY);
  let pump_ctx = ctx.clone();
  ctx.spawn(async move {
    while let Some(message) = messages.recv().await {
      match message {
        Message::Event { id, arguments } => {
          call(&pump_ctx, id, arguments);
        },
        Message::Drain(done) => {
          let _ = done.send(());
        },
      }
    }
  });
  with_registry(ctx, |r| r.pumps.insert(stream, sender.clone()));
  sender
}

/// Call one listener. Not async: a listener that waits for the next event would
/// otherwise keep it from coming.
fn call<'js>(ctx: &Ctx<'js>, id: u64, arguments: impl FnOnce(&Ctx<'js>) -> ferrijs::js::Result<Vec<Value<'js>>>) {
  let found = with_registry(ctx, |r| {
    let position = r.listeners.iter().position(|listener| listener.id == id)?;
    let listener = &r.listeners[position];
    let found = (
      listener.emitter.clone(),
      listener.event.clone(),
      listener.callback.clone(),
    );
    if listener.once {
      r.listeners.remove(position);
    }
    Some(found)
  });
  // Taken off since the event happened.
  let Some((emitter, event, callback)) = found else {
    return;
  };
  let returned = arguments(ctx).and_then(|arguments| callback.call_bracketed(ctx, (Rest(arguments),)));
  settle(ctx, emitter, event, returned);
}

/// The failure of a listener of `event`, or of a route handler: the `error`
/// listeners of the same emitter get it, as in Playwright's
/// `EventEmitter._handleListenerError`. Without any, or from one of them, it is
/// uncaught.
pub(crate) fn fail(ctx: &Ctx<'_>, emitter: &Emitter, event: &str, error: &ferrijs::js::Error) {
  let is_heard = event != ERROR
    && with_registry(ctx, |r| {
      let mut listeners = r.listeners.iter();
      listeners.any(|listener| &listener.emitter == emitter && listener.event == ERROR)
    });
  if !is_heard {
    return ferrijs::uncaught::report_error(ctx, error);
  }
  let thrown = if error.is_exception() {
    Ok(ctx.catch())
  } else {
    ferrijs::js::Exception::from_message(ctx.clone(), &error.to_string()).map(ferrijs::js::Exception::into_value)
  };
  match thrown {
    Ok(thrown) => emit(ctx, emitter, ERROR, &thrown),
    Err(error) => ferrijs::uncaught::report_error(ctx, &error),
  }
}

/// What becomes of a listener's call: see [`fail`] for one that throws, or
/// whose promise rejects.
fn settle<'js>(ctx: &Ctx<'js>, emitter: Emitter, event: String, returned: ferrijs::js::Result<Value<'js>>) {
  let promise = match returned {
    Ok(value) => value.into_promise(),
    Err(error) => return fail(ctx, &emitter, &event, &error),
  };
  let Some(promise) = promise else { return };
  let id = with_registry(ctx, |r| {
    let id = r.mint();
    r.pending.push(Pending {
      id,
      emitter,
      event,
      ignored: false,
      waiting: Vec::new(),
    });
    id
  });
  let task_ctx = ctx.clone();
  ctx.spawn(async move {
    let settled = promise.into_future::<Value<'js>>().await;
    let pending = with_registry(&task_ctx, |r| {
      let position = r.pending.iter().position(|pending| pending.id == id)?;
      Some(r.pending.swap_remove(position))
    });
    let (Err(error), Some(pending)) = (settled, pending) else {
      return;
    };
    if !pending.waiting.is_empty() {
      let thrown = ferrijs::host::Saved::save(&task_ctx, task_ctx.catch());
      for waiting in pending.waiting {
        let _ = waiting.send(thrown.clone());
      }
    } else if !pending.ignored {
      fail(&task_ctx, &pending.emitter, &pending.event, &error);
    }
  });
}

/// Add `listener` for `event`. `attach` puts it on the core emitter under that
/// name, to send what happens through the [`Delivery`] it is given.
pub(crate) fn listen<'js>(
  ctx: &Ctx<'js>,
  emitter: Emitter,
  event: impl Into<String>,
  listener: Function<'js>,
  mode: Mode,
  attach: impl FnOnce(&str, Delivery) -> Detach,
) {
  let event = event.into();
  let stream = emitter.stream();
  let pump = pump(ctx, stream);
  let id = with_registry(ctx, Registry::mint);
  let detach = attach(&event, Delivery { id, stream, pump });
  let listener = Listener {
    id,
    emitter,
    event,
    once: mode.once,
    callback: SavedCallback::save(ctx, listener),
    detach,
  };
  with_registry(ctx, |r| {
    let position = if mode.front { 0 } else { r.listeners.len() };
    r.listeners.insert(position, listener);
  });
}

/// Keep `callback` for `emitter` to call, until the emitter's are removed.
pub(crate) fn callback<'js>(
  ctx: &Ctx<'js>,
  emitter: Emitter,
  callback: Function<'js>,
) -> ferrijs::js::Result<Delivery> {
  let mut sends = None;
  listen(ctx, emitter, "", callback, Mode::default(), |_, delivery| {
    sends = Some(delivery);
    Box::new(|| {})
  });
  sends.ok_or_else(|| throw_named(ctx, "Error", "the listener was not attached"))
}

/// Call the listeners of `event` from the VM itself, for an emitter whose
/// events are read there.
pub(crate) fn emit<'js>(ctx: &Ctx<'js>, emitter: &Emitter, event: &str, argument: &Value<'js>) {
  let due: Vec<u64> = with_registry(ctx, |r| {
    r.listeners
      .iter()
      .filter(|listener| &listener.emitter == emitter && listener.event == event)
      .map(|listener| listener.id)
      .collect()
  });
  for id in due {
    call(ctx, id, |_| Ok(vec![argument.clone()]));
  }
}

/// The listeners of `event`, in the order they are called.
pub(crate) fn listeners<'js>(ctx: &Ctx<'js>, emitter: &Emitter, event: &str) -> ferrijs::js::Result<Vec<Value<'js>>> {
  let saved: Vec<SavedCallback> = with_registry(ctx, |r| {
    r.listeners
      .iter()
      .filter(|listener| &listener.emitter == emitter && listener.event == event)
      .map(|listener| listener.callback.clone())
      .collect()
  });
  saved
    .iter()
    .map(|callback| Ok(callback.restore(ctx)?.into_value()))
    .collect()
}

/// `off(event, listener?)`: `listener` where it was added, or every one of
/// `event`.
pub(crate) fn off<'js>(
  ctx: &Ctx<'js>,
  emitter: &Emitter,
  event: &str,
  listener: Option<&Function<'js>>,
) -> ferrijs::js::Result<()> {
  let Some(listener) = listener else {
    remove_all(ctx, emitter, Some(event));
    return Ok(());
  };
  let saved: Vec<(u64, SavedCallback)> = with_registry(ctx, |r| {
    r.listeners
      .iter()
      .filter(|listener| &listener.emitter == emitter && listener.event == event)
      .map(|listener| (listener.id, listener.callback.clone()))
      .collect()
  });
  let mut gone = Vec::new();
  for (id, callback) in saved {
    if callback.restore(ctx)?.as_value() == listener.as_value() {
      gone.push(id);
    }
  }
  remove(ctx, |listener| gone.contains(&listener.id));
  Ok(())
}

/// Remove every listener of the emitter, or those of one event.
pub(crate) fn remove_all(ctx: &Ctx<'_>, emitter: &Emitter, event: Option<&str>) {
  remove(ctx, |listener| {
    &listener.emitter == emitter && event.is_none_or(|event| listener.event == event)
  });
}

fn remove(ctx: &Ctx<'_>, mut gone: impl FnMut(&Listener) -> bool) {
  let removed: Vec<Listener> = with_registry(ctx, |r| r.listeners.extract_if(.., |listener| gone(listener)).collect());
  for listener in removed {
    (listener.detach)();
  }
}

/// The second half of `removeAllListeners(event?, { behavior })`, whose first
/// is [`remove_all`]: with a behavior, what running listeners reject with is
/// ignored, but by `wait`, which rejects with the first of it once they are done.
pub(crate) fn quiesce<'js>(
  ctx: &Ctx<'js>,
  emitter: &Emitter,
  event: Option<&str>,
  options: &Value<'js>,
) -> ferrijs::js::Result<Value<'js>> {
  let behavior = match options.as_object() {
    Some(options) => options.get::<_, Option<String>>("behavior")?,
    None => None,
  };
  let mut settled = Vec::new();
  if let Some(behavior) = behavior.filter(|behavior| behavior != "default") {
    with_registry(ctx, |r| {
      for pending in &mut r.pending {
        if &pending.emitter == emitter && event.is_none_or(|event| pending.event == event) {
          pending.ignored = true;
          if behavior == "wait" {
            let (done, receiver) = oneshot::channel();
            pending.waiting.push(done);
            settled.push(receiver);
          }
        }
      }
    });
  }
  let waiting_ctx = ctx.clone();
  let promise = ferrijs::js::Promise::wrap_future(ctx, async move {
    let mut thrown = None;
    for settled in settled {
      if let Ok(error) = settled.await {
        thrown.get_or_insert(error);
      }
    }
    match thrown {
      Some(error) => Err(waiting_ctx.throw(error.restore(&waiting_ctx)?)),
      None => ferrijs::js::Result::Ok(()),
    }
  })?;
  Ok(promise.into_value())
}

/// Wait until the listeners of everything that happened so far were called.
pub(crate) async fn drain(ctx: &Ctx<'_>) {
  let pumps: Vec<_> = with_registry(ctx, |r| r.pumps.values().cloned().collect());
  for pump in pumps {
    let (done, drained) = oneshot::channel();
    if pump.send(Message::Drain(done)).await.is_ok() {
      let _ = drained.await;
    }
  }
}
