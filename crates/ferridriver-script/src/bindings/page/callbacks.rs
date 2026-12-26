//! The session-shared callback registry (`PageCallbacks` userdata),
//! route entries, and exposed functions. Event listeners are in
//! [`crate::bindings::listeners`].

use std::sync::Arc;

use crate::bindings::convert::throw_named;

/// A persisted JS callback. Every callback dispatched outside its
/// registrar's own poll (event pump, route/exposeFunction jobs,
/// screencast frames) runs under the realm's one policy, the same one
/// the code that installed it ran under.
#[derive(Clone)]
pub(crate) struct SavedCallback {
  fun: ferrijs::host::Saved<ferrijs::js::Function<'static>>,
}

impl SavedCallback {
  /// Persist `f`.
  pub(crate) fn save<'js>(ctx: &ferrijs::js::Ctx<'js>, f: ferrijs::js::Function<'js>) -> Self {
    Self {
      fun: ferrijs::host::Saved::save(ctx, f),
    }
  }

  /// Restore the bare function (identity comparisons, direct calls).
  pub(crate) fn restore<'js>(&self, ctx: &ferrijs::js::Ctx<'js>) -> ferrijs::js::Result<ferrijs::js::Function<'js>> {
    self.fun.clone().restore(ctx)
  }

  /// Restore and synchronously invoke.
  pub(crate) fn call_bracketed<'js, A, R>(&self, ctx: &ferrijs::js::Ctx<'js>, args: A) -> ferrijs::js::Result<R>
  where
    A: ferrijs::js::IntoArgs<'js>,
    R: ferrijs::js::FromJs<'js>,
  {
    let f = self.fun.clone().restore(ctx)?;
    f.call(args)
  }

  /// Restore and invoke, then await the result (resolving a thenable).
  pub(crate) async fn call_bracketed_async<'js, A>(
    &self,
    ctx: &ferrijs::js::Ctx<'js>,
    args: A,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>>
  where
    A: ferrijs::js::IntoArgs<'js>,
  {
    let f = self.fun.clone().restore(ctx)?;
    let mp: ferrijs::js::MaybePromise<'js> = f.call(args)?;
    mp.into_future::<ferrijs::js::Value<'js>>().await
  }
}

/// Native registry for every page JS callback dispatched cross-task
/// (outside the `QuickJS` context, from a backend tokio task): `page.route`
/// handlers + URL predicates (keyed by registration id), `page.exposeFunction`
/// callbacks (keyed by registration id). All kept as `Persistent<Function>` in context
/// userdata — no `globalThis.__fd*`, exactly the `Persistent`/userdata
/// pattern the extension registry uses.
///
/// Single-threaded VM ⇒ `RefCell`, never `Arc`/`Mutex` (same rationale
/// as `BddUserData`).
#[derive(Default)]
pub(crate) struct PageCallbacks {
  /// `page.route` / `context.route` registrations keyed by id. The id
  /// comes from [`Self::next_route_id`] — registry-global, NOT
  /// per-wrapper: wrappers are minted freely (`locator.page()`,
  /// `frame.page()`, `page.context()`), so a per-wrapper counter would
  /// restart at 0 and silently overwrite another page's entry here.
  routes: rustc_hash::FxHashMap<u64, RouteEntry>,
  route_id_counter: u64,
  /// By registration, not by name: two pages may expose one name each.
  exposed: rustc_hash::FxHashMap<u64, SavedCallback>,
  exposed_calls: Arc<ExposedCalls>,
  /// `addLocatorHandler` JS callbacks, keyed by core-registry uid so the
  /// cross-task dispatch bridge can restore the persisted function.
  locator_handlers: rustc_hash::FxHashMap<u64, SavedCallback>,
  /// `routeWebSocket` handlers, keyed by a registry-global id. Restored by id inside
  /// `async_with` from the cross-task WS dispatch (never moved across
  /// threads — same discipline as `routes`).
  ws_callbacks: rustc_hash::FxHashMap<u64, SavedCallback>,
  /// Owner of each `ws_callbacks` entry, so a closing page/context can
  /// release its persisted WS handlers — the session VM outlives both.
  ws_owners: rustc_hash::FxHashMap<u64, RouteOwner>,
  /// Ids registered via `page.exposeFunction`, per backend page id: page
  /// close is what releases the persisted callbacks.
  exposed_by_page: rustc_hash::FxHashMap<usize, Vec<u64>>,
}

/// How many calls pages made of what a realm exposed, and how many of them the
/// realm has run up to where they first wait.
#[derive(Default)]
pub(crate) struct ExposedCalls {
  made: std::sync::atomic::AtomicU64,
  begun: std::sync::atomic::AtomicU64,
  turn: tokio::sync::Notify,
}

impl ExposedCalls {
  fn made(self: &Arc<Self>) -> ExposedCall {
    self.made.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    ExposedCall(Arc::clone(self))
  }

  /// Wait until as many calls have begun as were made by now.
  pub(crate) async fn begun(&self) {
    use std::sync::atomic::Ordering::Acquire;
    let made = self.made.load(Acquire);
    while self.begun.load(Acquire) < made {
      let turn = self.turn.notified();
      tokio::pin!(turn);
      turn.as_mut().enable();
      if self.begun.load(Acquire) < made {
        turn.await;
      }
    }
  }
}

/// A call that was made. Dropped once it has begun, or cannot any more.
struct ExposedCall(Arc<ExposedCalls>);

impl Drop for ExposedCall {
  fn drop(&mut self) {
    self.0.begun.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    self.0.turn.notify_waiters();
  }
}

/// What the pages called while the call that asks for it was running.
pub(crate) fn exposed_calls(ctx: &ferrijs::js::Ctx<'_>) -> Arc<ExposedCalls> {
  with_page_callbacks(ctx, |r| Arc::clone(&r.exposed_calls))
}

/// A callback kept for pages to call.
#[derive(Clone)]
pub(crate) struct Exposed {
  pub(crate) id: u64,
  calls: Arc<ExposedCalls>,
}

/// Identity of the object a route was registered through, so
/// `unroute(fn)` / `unrouteAll` / close-time cleanup only touch that
/// owner's registrations and never a sibling page's or context's.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum RouteOwner {
  /// `ferridriver::Page::backend_page_id()` — stable across the many
  /// `PageJs` wrappers a session mints for the same page.
  Page(usize),
  /// Core context name — stable across `BrowserContextJs` wrappers
  /// (`page.context()` mints a fresh `Arc<BrowserContext>` per call, so
  /// pointer identity is not usable).
  Context(String),
}

/// One `route(matcher, handler)` registration in [`PageCallbacks`].
pub(crate) struct RouteEntry {
  owner: RouteOwner,
  handler: SavedCallback,
  /// Identity of the CORE handler closure this registration installed,
  /// so `unroute(url, handler)` can name exactly this route rather than
  /// every route sharing its matcher.
  handler_id: usize,
  /// JS URL predicate, when the route was registered with a function
  /// instead of a string/RegExp matcher.
  pred: Option<SavedCallback>,
  /// The matcher the core knows the route by. For a predicate route it is an
  /// always-true one, told apart by identity.
  matcher: ferridriver::url_matcher::UrlMatcher,
}

/// One registration, for `unroute` to compare with what it was given.
pub(crate) struct RegisteredHandler {
  pub(crate) id: u64,
  pub(crate) handler: SavedCallback,
  pub(crate) handler_id: usize,
  pub(crate) pred: Option<SavedCallback>,
  pub(crate) matcher: ferridriver::url_matcher::UrlMatcher,
}

impl PageCallbacks {
  /// Next registry-global route id (single VM thread; plain counter).
  pub(crate) fn next_route_id(&mut self) -> u64 {
    let id = self.route_id_counter;
    self.route_id_counter += 1;
    id
  }

  pub(crate) fn insert_route(
    &mut self,
    id: u64,
    owner: RouteOwner,
    handler: SavedCallback,
    handler_id: usize,
    pred: Option<SavedCallback>,
    matcher: ferridriver::url_matcher::UrlMatcher,
  ) {
    self.routes.insert(
      id,
      RouteEntry {
        owner,
        handler,
        handler_id,
        pred,
        matcher,
      },
    );
  }

  pub(crate) fn get_route_handler(&self, id: u64) -> Option<SavedCallback> {
    self.routes.get(&id).map(|e| e.handler.clone())
  }

  /// Store a `routeWebSocket` handler under its owning page/context, so close-time cleanup can
  /// release it.
  pub(crate) fn insert_ws_callback(&mut self, id: u64, owner: RouteOwner, cb: SavedCallback) {
    self.ws_owners.insert(id, owner);
    self.ws_callbacks.insert(id, cb);
  }

  /// Release every WS callback registered through `owner`.
  pub(crate) fn remove_ws_callbacks_for_owner(&mut self, owner: &RouteOwner) {
    let ids: Vec<u64> = self
      .ws_owners
      .iter()
      .filter(|(_, o)| *o == owner)
      .map(|(id, _)| *id)
      .collect();
    for id in ids {
      self.ws_owners.remove(&id);
      self.ws_callbacks.remove(&id);
    }
  }

  /// Release every `page.exposeFunction` callback `page_key` registered.
  pub(crate) fn remove_exposed_for_page(&mut self, page_key: usize) {
    for id in self.exposed_by_page.remove(&page_key).unwrap_or_default() {
      self.exposed.remove(&id);
    }
  }

  /// Restore a WS callback by id (inside `async_with`).
  pub(crate) fn get_ws_callback(&self, id: u64) -> Option<SavedCallback> {
    self.ws_callbacks.get(&id).cloned()
  }

  pub(crate) fn get_route_pred(&self, id: u64) -> Option<SavedCallback> {
    self.routes.get(&id).and_then(|e| e.pred.clone())
  }

  pub(crate) fn routes_for_owner(&self, owner: &RouteOwner) -> Vec<RegisteredHandler> {
    self
      .routes
      .iter()
      .filter(|(_, e)| &e.owner == owner)
      .map(|(id, e)| RegisteredHandler {
        id: *id,
        handler: e.handler.clone(),
        handler_id: e.handler_id,
        pred: e.pred.clone(),
        matcher: e.matcher.clone(),
      })
      .collect()
  }

  pub(crate) fn remove_route(&mut self, id: u64) {
    self.routes.remove(&id);
  }

  /// Drop every registration owned by `owner` (page `unrouteAll`, or a
  /// page closing — its persisted handlers must not outlive it on the
  /// session VM).
  pub(crate) fn remove_routes_for_owner(&mut self, owner: &RouteOwner) {
    self.routes.retain(|_, e| &e.owner != owner);
  }

  pub(crate) fn insert_locator_handler(&mut self, id: u64, cb: SavedCallback) {
    self.locator_handlers.insert(id, cb);
  }

  pub(crate) fn get_locator_handler(&self, id: u64) -> Option<SavedCallback> {
    self.locator_handlers.get(&id).cloned()
  }

  pub(crate) fn remove_locator_handler(&mut self, id: u64) {
    self.locator_handlers.remove(&id);
  }
}

/// Ensure the page-callbacks userdata exists on this context.
/// Idempotent; called at `Session::create` and defensively from the
/// `page.route` / `exposeFunction` / `startScreencast` bindings.
pub(crate) fn ensure_page_callbacks(ctx: &ferrijs::js::Ctx<'_>) {
  ferrijs::host::with_or_default(ctx, |_: &mut PageCallbacks| ());
}

pub(crate) fn with_page_callbacks<R>(ctx: &ferrijs::js::Ctx<'_>, f: impl FnOnce(&mut PageCallbacks) -> R) -> R {
  ferrijs::host::with_or_default(ctx, f)
}

/// Playwright's `BindingSource` for an `exposeBinding` callback: the
/// live `{ context, page, frame }` the call came from, each the object
/// that already stands for it. A source with no page behind it (the
/// page went away as its call was dispatched) has none of the three.
fn binding_source_object<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  source: &ferridriver::events::BindingSource,
) -> ferrijs::js::Result<ferrijs::js::Object<'js>> {
  let object = ferrijs::js::Object::new(ctx.clone())?;
  if let Some(context) = source.live_context() {
    object.set("context", crate::bindings::identity::context_object(ctx, context)?)?;
  }
  if let Some(page) = source.live_page() {
    object.set("page", crate::bindings::identity::page_object(ctx, page)?)?;
  }
  if let Some(frame) = source.live_frame() {
    object.set("frame", crate::bindings::identity::frame_object(ctx, frame)?)?;
  }
  Ok(object)
}

/// Call an exposed callback and settle it the way the page-side caller
/// sees it: the awaited return value, or the message it threw.
async fn settle_exposed_call<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  callback: &ferrijs::js::Function<'js>,
  args: ferrijs::js::Args<'js>,
  call: ExposedCall,
) -> ferrijs::js::Result<Result<ferridriver::BindingReturn, ferridriver::BindingError>> {
  let returned = async {
    let value: ferrijs::js::Result<ferrijs::js::MaybePromise<'js>> = args.apply(callback);
    drop(call);
    let value = value?;
    let value = value.into_future::<ferrijs::js::Value<'js>>().await?;
    // Serialized as an evaluate argument, as Playwright's
    // `serializeArgument(result)`: rich types and `undefined` cross as
    // themselves, a `JSHandle` as the object it refers to, and a
    // function is an error.
    crate::bindings::convert::quickjs_arg_to_serialized(ctx, Some(value))
  }
  .await;
  match returned {
    Ok(argument) => Ok(Ok(argument.into())),
    Err(ferrijs::js::Error::Exception) => {
      let thrown = ctx.catch();
      Ok(Err(match thrown.as_exception() {
        Some(exception) => {
          let message = exception.message().unwrap_or_default();
          let stack = exception.stack().map(|stack| format!("Error: {message}\n{stack}"));
          ferridriver::BindingError::Error { message, stack }
        },
        None => match crate::bindings::convert::serde_from_js::<serde_json::Value>(ctx, thrown.clone()) {
          Ok(value) => ferridriver::BindingError::Value(value),
          Err(_) => format!("{thrown:?}").into(),
        },
      }))
    },
    Err(other) => Err(other),
  }
}

/// The binding behind a function passed in an argument with
/// `exposeFunctions`: each page-side call runs it with the spread call
/// arguments. Released with the other callbacks of `page_key` when that
/// page closes; a context's live as long as the session.
pub(crate) fn argument_function<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  callback: ferrijs::js::Function<'js>,
  page_key: Option<usize>,
) -> ferrijs::js::Result<ferridriver::protocol::ArgFunction> {
  let vm = ferrijs::vm_handle(ctx)
    .ok_or_else(|| throw_named(ctx, "Error", "exposeFunctions requires the script engine's VM handle"))?;
  let exposed = keep_exposed(ctx, callback, page_key);
  Ok(ferridriver::protocol::ArgFunction {
    name: ferridriver::protocol::ArgFunction::fresh_name(),
    binding: Arc::new(move |_source, args| Box::pin(call_exposed(vm.clone(), exposed.clone(), None, args))),
  })
}

/// Keep `callback` for a page to call, until `page_key` closes if it belongs
/// to one page. Answers with what [`call_exposed`] calls it by.
pub(crate) fn keep_exposed<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  callback: ferrijs::js::Function<'js>,
  page_key: Option<usize>,
) -> Exposed {
  let saved = SavedCallback::save(ctx, callback);
  with_page_callbacks(ctx, |r| {
    let id = r.next_route_id();
    r.exposed.insert(id, saved);
    if let Some(page_key) = page_key {
      r.exposed_by_page.entry(page_key).or_default().push(id);
    }
    Exposed {
      id,
      calls: Arc::clone(&r.exposed_calls),
    }
  })
}

/// Run an exposed callback for a page: with where the call came from first, for
/// a binding, and then the arguments spread.
pub(crate) async fn call_exposed(
  vm: ferrijs::VmHandle,
  exposed: Exposed,
  source: Option<ferridriver::events::BindingSource>,
  args: ferridriver::protocol::SerializedValue,
) -> Result<ferridriver::BindingReturn, ferridriver::BindingError> {
  let id = exposed.id;
  let call = exposed.calls.made();
  let out: Result<
    ferrijs::js::Result<Result<ferridriver::BindingReturn, ferridriver::BindingError>>,
    crate::error::ScriptError,
  > = crate::vm_with!(vm => |ctx| {
    let saved = with_page_callbacks(&ctx, |r| r.exposed.get(&id).cloned())
      .ok_or_else(|| throw_named(&ctx, "Error", "the exposed function is gone"))?;
    let f = saved.restore(&ctx)?;
    let mut call_args = ferrijs::js::Args::new_unsized(ctx.clone());
    if let Some(source) = &source {
      call_args.push_arg(binding_source_object(&ctx, source)?)?;
    }
    let passed = crate::bindings::convert::serialized_value_to_quickjs(&ctx, &args)?;
    if let Some(passed) = passed.as_array() {
      for value in passed.iter::<ferrijs::js::Value<'_>>() {
        call_args.push_arg(value?)?;
      }
    }
    settle_exposed_call(&ctx, &f, call_args, call).await
  })
  .await;
  exposed_outcome(out)
}

/// Flatten a VM round-trip of [`settle_exposed_call`] into the outcome an
/// exposed binding hands back to the page.
fn exposed_outcome<E: std::fmt::Display, F: std::fmt::Display>(
  out: Result<Result<Result<ferridriver::BindingReturn, ferridriver::BindingError>, F>, E>,
) -> Result<ferridriver::BindingReturn, ferridriver::BindingError> {
  match out {
    Ok(Ok(outcome)) => outcome,
    Ok(Err(e)) => Err(e.to_string().into()),
    Err(e) => Err(e.to_string().into()),
  }
}

/// Drop a stashed exposed-binding callback (binding disposed).
pub(crate) fn remove_exposed_callback(ctx: &ferrijs::js::Ctx<'_>, id: u64) {
  with_page_callbacks(ctx, |r| r.exposed.remove(&id));
}

/// Release what routed sockets of `owner` were given to call.
pub(crate) fn release_socket_routes(ctx: &ferrijs::js::Ctx<'_>, owner: RouteOwner) {
  crate::bindings::listeners::remove_all(ctx, &crate::bindings::listeners::Emitter::SocketRoute(owner), None);
}
