//! `sidecars` JS binding: connect to a declared sidecar process and drive
//! it with `send(method, params?)` (Promise) plus pushed events
//! (`on`/`once`/`off`). The transport lives in [`crate::sidecar`]; this is
//! the `QuickJS` surface.
//!
//! Connecting is by declared name only — `sidecars.connect(name)` resolves a
//! `[[sidecars]]` spec the operator configured; scripts cannot spawn an
//! arbitrary process (that would defeat the sandbox). One warm instance per
//! name per session.
//!
//! Pushed events (id-less `{method, params}` frames the child writes) are
//! dispatched to JS listeners by ONE pump task per connected handle. The
//! pump is spawned onto the `QuickJS` runtime's OWN executor via
//! [`ferrijs::js::Ctx::spawn`] (the same mechanism `setInterval` uses), so it
//! is only polled by whichever future holds the runtime lock — a long-lived
//! `tokio::spawn` + per-event `async_with` loop is the shape that crashed
//! here historically (see `bindings::listeners`). The pump owns a
//! `broadcast::Receiver`; for each event it restores the matching listeners
//! (`Persistent<Function>` in context userdata, keyed by handle/event) and
//! calls them. The channel is bounded (1024); if a listener falls far enough
//! behind that the channel laps it, those events are dropped (logged, never
//! panics).
//!
//! The pump is only polled while the runtime is being driven (inside a script
//! execution / its awaits). Events that arrive while no script is running
//! buffer in the broadcast channel until the next VM activity.

use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use std::sync::atomic::{AtomicU64, Ordering};

use ferrijs::host::Saved as Persistent;
use ferrijs::js::{Class, Ctx, Function, IntoJs, Opt, Value};
use rustc_hash::FxHashMap;
use tokio::sync::{Mutex, Notify};

use crate::sidecar::{Sidecar, SidecarSpec};

const DEFAULT_SEND_TIMEOUT_MS: u64 = 30_000;

/// Live sidecar transports by declared name. A session gets one of its own
/// unless its host hands it a shared pool: a sidecar is a request/response
/// service, so VMs a host builds and discards (a BDD step VM per feature or
/// per scenario) can share one warm process rather than each spawning a
/// cold one.
#[derive(Clone, Default)]
pub struct SidecarPool(Arc<Mutex<FxHashMap<String, Arc<Sidecar>>>>);

impl std::fmt::Debug for SidecarPool {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str("SidecarPool")
  }
}

/// A fresh, empty pool.
#[must_use]
pub fn sidecar_pool() -> SidecarPool {
  SidecarPool::default()
}

/// Monotonic source of both connection-handle ids and per-listener ids.
/// Globally unique is stronger than needed (listener ids only need to be
/// unique within a handle) but keeps the counter logic trivial.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn throw(ctx: &Ctx<'_>, msg: &str) -> ferrijs::js::Error {
  ferrijs::js::Exception::throw_message(ctx, msg)
}

/// The `sidecars` global: the declared specs + the per-session live-connection
/// cache.
#[ferrijs::class(rename = "Sidecars")]
pub struct SidecarsJs {
  specs: Arc<FxHashMap<String, SidecarSpec>>,
  live: Arc<Mutex<FxHashMap<String, Arc<Sidecar>>>>,
}

#[ferrijs::methods]
impl SidecarsJs {
  /// `sidecars.connect(name)` → `Promise<Sidecar>`. Spawns on first connect;
  /// later calls for the same name return the warm transport (each call still
  /// yields a fresh handle with its own listeners). A dead cached transport
  /// (child died, or some handle `close()`d it) is evicted and respawned —
  /// never handed back as a corpse whose every `send` fails `Closed`.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when `name` is not a declared sidecar or its
  /// process cannot be spawned.
  #[js(rename = "connect")]
  pub async fn connect<'js>(&self, ctx: Ctx<'js>, name: String) -> ferrijs::js::Result<Value<'js>> {
    let Some(spec) = self.specs.get(&name).cloned() else {
      return Err(throw(
        &ctx,
        &format!("sidecars.connect: unknown sidecar '{name}' — declare it under [[sidecars]]"),
      ));
    };
    let inner = {
      let mut live = self.live.lock().await;
      match live.get(&name) {
        Some(existing) if !existing.is_closed() => Arc::clone(existing),
        _ => {
          let s = Sidecar::connect(&spec).await.map_err(|e| throw(&ctx, &e.to_string()))?;
          live.insert(name, Arc::clone(&s));
          s
        },
      }
    };
    let wrapper = SidecarJs {
      inner,
      default_timeout_ms: DEFAULT_SEND_TIMEOUT_MS,
      handle_id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
      pump: Arc::new(StdMutex::new(None)),
      live: Arc::clone(&self.live),
    };
    let instance = Class::instance(ctx.clone(), wrapper)?;
    IntoJs::into_js(instance, &ctx)
  }
}

/// `send(method, params, options)`: how long this one request may take,
/// for a method known to be slow (creating a user, reading a mailbox),
/// in place of the transport's 30 s default.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SendOptions {
  pub timeout_ms: Option<u64>,
}

impl<'js> ferrijs::js::FromJs<'js> for SendOptions {
  fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> ferrijs::js::Result<Self> {
    if value.is_undefined() || value.is_null() {
      return Ok(Self::default());
    }
    crate::bindings::convert::serde_from_js(ctx, value)
  }
}

/// Per-context registry of event listeners, keyed by connection-handle id
/// then by event name. Lives in context userdata so the single-threaded VM
/// owns the `Persistent` callbacks; the pump task restores them by id from
/// inside an `async_with` re-entry and never moves them across threads
/// (`Persistent<Function>` is not `Send`) — the same discipline `page.route`
/// uses for its handler registry.
type ListenerEntry = (u64, Persistent<Function<'static>>);
type EventListeners = FxHashMap<String, Vec<ListenerEntry>>;

#[derive(Default)]
struct SidecarListeners {
  by_handle: FxHashMap<u64, EventListeners>,
}

fn with_sidecar_listeners<R>(ctx: &Ctx<'_>, f: impl FnOnce(&mut SidecarListeners) -> R) -> R {
  ferrijs::host::with_or_default(ctx, f)
}

/// A connected sidecar handle.
#[ferrijs::class(rename = "Sidecar")]
pub struct SidecarJs {
  inner: Arc<Sidecar>,
  default_timeout_ms: u64,
  /// Identifies this handle's listener bucket in the context registry.
  handle_id: u64,
  /// Cancellation handle for the one event-pump task, set on the first `on`.
  /// `Some` ⇒ the pump is running; notifying it stops the loop. The pump
  /// future itself lives on the runtime executor and is also dropped when
  /// the VM tears down.
  pump: Arc<StdMutex<Option<Arc<Notify>>>>,
  /// The session connection cache this handle's transport lives in, so
  /// `close()` can evict the now-dead entry (the next `connect` then
  /// respawns instead of returning the corpse).
  live: Arc<Mutex<FxHashMap<String, Arc<Sidecar>>>>,
}

impl Drop for SidecarJs {
  fn drop(&mut self) {
    let stop = self
      .pump
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner)
      .take();
    if let Some(stop) = stop {
      stop.notify_waiters();
    }
  }
}

impl SidecarJs {
  /// Start the one event-pump for this handle if it is not already running.
  /// The pump runs on the `QuickJS` runtime's own executor (`ctx.spawn`), so it
  /// only ever touches the interpreter from the interpreter thread. It owns a
  /// `broadcast::Receiver` and dispatches each id-less frame to every callback
  /// registered (in context userdata) for this handle + event.
  fn ensure_pump(&self, ctx: &Ctx<'_>) {
    let mut guard = self.pump.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.is_some() {
      return;
    }
    let stop = Arc::new(Notify::new());
    let stop_for_task = Arc::clone(&stop);
    let mut rx = self.inner.subscribe();
    let handle_id = self.handle_id;
    let pump_ctx = ctx.clone();
    ctx.spawn(async move {
      loop {
        let event = tokio::select! {
          () = stop_for_task.notified() => break,
          ev = rx.recv() => ev,
        };
        match event {
          Ok((method, params)) => {
            // Already on the interpreter thread — restore + invoke directly.
            // A throwing listener is swallowed so one bad callback can't kill
            // the pump.
            let targets: Vec<Persistent<Function<'static>>> = with_sidecar_listeners(&pump_ctx, |r| {
              r.by_handle
                .get(&handle_id)
                .and_then(|m| m.get(&method))
                .map_or_default(|v| v.iter().map(|(_, f)| f.clone()).collect())
            });
            if targets.is_empty() {
              continue;
            }
            let Ok(arg) = crate::bindings::convert::json_to_js(&pump_ctx, &params) else {
              continue;
            };
            for f in targets {
              if let Ok(func) = f.restore(&pump_ctx) {
                let _: ferrijs::js::Result<Value<'_>> = func.call((arg.clone(),));
              }
            }
          },
          Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
            // Bounded channel lapped a slow consumer: drop those events.
            tracing::warn!(dropped = n, "sidecar event pump lagged; dropped {n} event(s)");
          },
          Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
        }
      }
    });
    *guard = Some(stop);
  }
}

#[ferrijs::methods]
impl SidecarJs {
  /// `send(method, params?)` → `Promise<result>`. Rejects on a child
  /// `{error}` reply, timeout, or a closed transport.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for unserializable `params`, or an `Error`
  /// on a child `{error}` reply, a timeout, or a closed transport.
  #[js(rename = "send")]
  pub async fn send<'js>(
    &self,
    ctx: Ctx<'js>,
    method: String,
    params: Opt<Value<'js>>,
    options: Opt<SendOptions>,
  ) -> ferrijs::js::Result<Value<'js>> {
    let params_json = match params.0 {
      Some(v) if !v.is_null() && !v.is_undefined() => {
        Some(crate::bindings::convert::serde_from_js::<serde_json::Value>(&ctx, v)?)
      },
      _ => None,
    };
    let timeout_ms = options.0.and_then(|o| o.timeout_ms).unwrap_or(self.default_timeout_ms);
    match self.inner.send(&method, params_json, timeout_ms).await {
      Ok(res) => crate::bindings::convert::json_to_js(&ctx, &res),
      Err(e) => Err(throw(&ctx, &e.to_string())),
    }
  }

  /// `sendMany(calls)` → `Promise<result[]>`. `calls` is an array of
  /// `{ method, params? }`. All requests are issued as ONE batch (one write
  /// syscall, one pending registration) and awaited together, then the
  /// results are returned positionally. Rejects on the first `{error}`
  /// reply / timeout (Promise.all semantics) — the direct, lower-overhead
  /// replacement for `Promise.all(items.map(x => sc.send(x.method, x.params)))`,
  /// collapsing N JS promises + the Promise.all aggregation into one.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when `calls` is not an array of
  /// `{ method, params? }` or on the first `{error}` reply, timeout or closed
  /// transport; with a `TypeError` for unserializable `params`.
  #[js(rename = "sendMany")]
  pub async fn send_many<'js>(&self, ctx: Ctx<'js>, calls: Value<'js>) -> ferrijs::js::Result<Value<'js>> {
    let arr = calls
      .as_array()
      .ok_or_else(|| throw(&ctx, "sendMany: expected an array of { method, params? }"))?;
    let mut reqs: Vec<(String, Option<serde_json::Value>)> = Vec::with_capacity(arr.len());
    for i in 0..arr.len() {
      let item: Value<'js> = arr.get(i)?;
      let obj = item
        .into_object()
        .ok_or_else(|| throw(&ctx, "sendMany: each item must be an object { method, params? }"))?;
      let method: String = obj
        .get::<_, Option<String>>("method")?
        .ok_or_else(|| throw(&ctx, "sendMany: each item needs a string 'method'"))?;
      let params_val: Value<'js> = obj.get("params")?;
      let params = if params_val.is_null() || params_val.is_undefined() {
        None
      } else {
        Some(crate::bindings::convert::serde_from_js::<serde_json::Value>(
          &ctx, params_val,
        )?)
      };
      reqs.push((method, params));
    }

    let results = self.inner.send_many(reqs, self.default_timeout_ms).await;
    let out = ferrijs::js::Array::new(ctx.clone())?;
    for (i, r) in results.into_iter().enumerate() {
      match r {
        Ok(v) => out.set(i, crate::bindings::convert::json_to_js(&ctx, &v)?)?,
        Err(e) => return Err(throw(&ctx, &e.to_string())),
      }
    }
    Ok(out.into_value())
  }

  /// `on(event, cb)` → unsubscribe function. Registers `cb` for `event`'s
  /// pushed frames and starts the pump on first use. Calling the returned
  /// function removes exactly this listener.
  ///
  /// # Errors
  ///
  /// Throws when the unsubscribe function cannot be created.
  #[js(rename = "on")]
  pub fn on<'js>(&self, ctx: Ctx<'js>, event: String, cb: Function<'js>) -> ferrijs::js::Result<Function<'js>> {
    let lid = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let saved = Persistent::save(&ctx, cb);
    let handle_id = self.handle_id;
    with_sidecar_listeners(&ctx, |r| {
      r.by_handle
        .entry(handle_id)
        .or_default()
        .entry(event.clone())
        .or_default()
        .push((lid, saved));
    });
    self.ensure_pump(&ctx);

    Function::new(ctx, move |ctx: Ctx<'_>| {
      with_sidecar_listeners(&ctx, |r| {
        if let Some(v) = r.by_handle.get_mut(&handle_id).and_then(|m| m.get_mut(&event)) {
          v.retain(|(id, _)| *id != lid);
        }
      });
    })
  }

  /// `once(event)` → `Promise<params>`. Resolves with the next matching
  /// event's params, then auto-unsubscribes (its dedicated receiver is
  /// dropped). Independent of `on`'s listener registry.
  #[js(rename = "once")]
  #[must_use]
  pub fn once<'js>(
    &self,
    ctx: Ctx<'js>,
    event: String,
  ) -> ferrijs::js::Promised<impl std::future::Future<Output = ferrijs::js::Result<Value<'js>>> + 'js> {
    // Listening from the call, before the promise is first awaited.
    let mut rx = self.inner.subscribe();
    ferrijs::js::Promised::from(async move {
      loop {
        match rx.recv().await {
          Ok((method, params)) if method == event => {
            return crate::bindings::convert::json_to_js(&ctx, &params);
          },
          Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {},
          Err(tokio::sync::broadcast::error::RecvError::Closed) => {
            return Err(throw(&ctx, "sidecar closed while waiting for event"));
          },
        }
      }
    })
  }

  /// `off(event, cb?)`. With `cb`, drops that one listener (by `===`
  /// identity); without it, drops every listener for `event`.
  #[js(rename = "off")]
  pub fn off<'js>(
    &self,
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
    cb: Opt<Function<'js>>,
  ) {
    let handle_id = self.handle_id;
    with_sidecar_listeners(&ctx, |r| {
      let Some(by_event) = r.by_handle.get_mut(&handle_id) else {
        return;
      };
      match &cb.0 {
        Some(target) => {
          if let Some(v) = by_event.get_mut(&event) {
            v.retain(|(_, f)| {
              !f.clone()
                .restore(&ctx)
                .is_ok_and(|restored| restored.as_value() == target.as_value())
            });
          }
        },
        None => {
          by_event.remove(&event);
        },
      }
    });
  }

  /// `close()` → `Promise<void>`. Stops the event pump, closes the
  /// transport and reaps the child (and its process group).
  ///
  /// Close is TRANSPORT-scoped, not handle-scoped: every handle from
  /// `connect(name)` shares one child process, so closing any of them
  /// closes it for all. The cache entry is evicted, so a later
  /// `connect(name)` spawns a fresh child.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when closing the transport fails.
  #[js(rename = "close")]
  pub async fn close(&self, ctx: Ctx<'_>) -> ferrijs::js::Result<()> {
    let stop = self
      .pump
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner)
      .take();
    if let Some(stop) = stop {
      stop.notify_waiters();
    }
    with_sidecar_listeners(&ctx, |r| {
      r.by_handle.remove(&self.handle_id);
    });
    {
      let mut live = self.live.lock().await;
      // Guard with pointer identity: if the cache already holds a
      // respawned transport under this name, leave it alone.
      if live.get(self.inner.name()).is_some_and(|s| Arc::ptr_eq(s, &self.inner)) {
        live.remove(self.inner.name());
      }
    }
    self.inner.close().await.map_err(|e| throw(&ctx, &e.to_string()))
  }

  #[js(rename = "name")]
  #[must_use]
  pub fn name(&self) -> String {
    self.inner.name().to_string()
  }
}

/// A `sidecars` that connects to these and no others, for a realm without the global.
///
/// # Errors
///
/// When the engine cannot make the object.
pub fn sidecars_of<'js>(ctx: &Ctx<'js>, specs: &[SidecarSpec]) -> ferrijs::js::Result<Value<'js>> {
  let hidden = ferrijs::js::Object::new(ctx.clone())?;
  Class::<SidecarsJs>::define(&hidden)?;
  Class::<SidecarJs>::define(&hidden)?;
  let specs = specs.iter().map(|spec| (spec.name.clone(), spec.clone()));
  let sidecars = SidecarsJs {
    specs: Arc::new(specs.collect()),
    live: sidecar_pool().0,
  };
  Class::instance(ctx.clone(), sidecars)?.into_js(ctx)
}

/// Install the `sidecars` global. Always installed (even with no declared
/// specs) so `sidecars.connect` exists and rejects unknown names clearly.
///
/// # Errors
///
/// When defining the classes, creating the instance or setting the global
/// fails.
pub fn install_sidecars(ctx: &Ctx<'_>, specs: &[SidecarSpec], pool: Option<SidecarPool>) -> ferrijs::js::Result<()> {
  let g = ctx.globals();
  Class::<SidecarsJs>::define(&g)?;
  Class::<SidecarJs>::define(&g)?;
  let mut map = FxHashMap::default();
  for s in specs {
    map.insert(s.name.clone(), s.clone());
  }
  let inst = Class::instance(
    ctx.clone(),
    SidecarsJs {
      specs: Arc::new(map),
      live: pool.unwrap_or_else(sidecar_pool).0,
    },
  )?;
  g.set("sidecars", inst)?;
  crate::bindings::runtime::mirror_global(ctx, "sidecars")?;
  Ok(())
}
