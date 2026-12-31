//! `defineNetworkFixture` of `@msw/playwright`, whose handlers ferrimock runs.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use ferridriver::context::BrowserContext;
use ferridriver::mock::{MockRouter, Unhandled};
use ferrijs::host::Saved;
use ferrijs::js::{Class, Ctx, Func, Object, Opt, Rest, This, Value};

use super::mounted::{register_mounted_mock, unregister_mounted_mock};
use crate::bindings::convert::{FerriResultCtxExt, throw_named};
use crate::bindings::page::callbacks::SavedCallback;

type SavedHandler = Saved<Value<'static>>;

/// What becomes of a request that no handler answers: MSW's `onUnhandledFrame`.
#[derive(Clone)]
enum OnUnhandled {
  Bypass,
  Warn,
  Error,
  Call(SavedCallback),
}

struct Fixture {
  context: BrowserContext,
  router: Arc<MockRouter>,
  /// Those of the options, or of the last `resetHandlers` that was given some.
  initial: Vec<SavedHandler>,
  /// All that are in use, the ones that come first first.
  current: Vec<SavedHandler>,
  /// The mocks of the initial handlers that answer requests.
  initial_mocks: Vec<String>,
  /// The mocks of all WebSocket handlers, which are made anew with each change:
  /// those of one URL are one mock.
  socket_mocks: Vec<String>,
  relative_mocks: Vec<String>,
  on_unhandled: OnUnhandled,
  /// Whether [`OnUnhandled`] needs the realm, as every request that no handler
  /// answers asks.
  asks: Arc<AtomicU8>,
  mounted: Option<super::MockRouteHandleJs>,
}

const NEVER: u8 = 0;
const NOT_FOR_ASSETS: u8 = 1;
const ALWAYS: u8 = 2;

#[derive(Default)]
struct Fixtures {
  next: u64,
  open: rustc_hash::FxHashMap<u64, Fixture>,
}

fn with_fixture<R>(ctx: &Ctx<'_>, id: u64, f: impl FnOnce(&mut Fixture) -> R) -> ferrijs::js::Result<R> {
  ferrijs::host::with_or_default(ctx, |fixtures: &mut Fixtures| fixtures.open.get_mut(&id).map(f))
    .ok_or_else(|| throw_named(ctx, "Error", "the browser context of the network is closed"))
}

/// Whether a handler is one of `ws.link`, by its `kind`.
fn is_of_socket(handler: &Value<'_>) -> bool {
  handler
    .as_object()
    .and_then(|handler| handler.get::<_, String>("kind").ok())
    .is_some_and(|kind| kind == "websocket")
}

fn check_handlers(ctx: &Ctx<'_>, handlers: &[Value<'_>], message: &str) -> ferrijs::js::Result<()> {
  if handlers.iter().any(Value::is_array) {
    return Err(throw_named(ctx, "Error", message));
  }
  Ok(())
}

fn taken<'js>(ctx: &Ctx<'js>, handlers: &[Value<'js>]) -> ferrijs::js::Result<Vec<ferrimock::scripting::TakenMock>> {
  let vm = ferrijs::vm_handle(ctx).ok_or_else(|| throw_named(ctx, "Error", "the realm is closing"))?;
  ferrimock::scripting::take_handlers(ctx, vm, handlers)
    .map_err(|error| throw_named(ctx, "TypeError", error.to_string()))
}

impl Fixture {
  /// Add mocks for those of `handlers` that answer requests.
  fn add<'js>(&mut self, ctx: &Ctx<'js>, handlers: &[Value<'js>], at_run_time: bool) -> ferrijs::js::Result<()> {
    let of_requests: Vec<Value<'js>> = handlers
      .iter()
      .filter(|handler| !is_of_socket(handler))
      .cloned()
      .collect();
    let taken = taken(ctx, &of_requests)?;
    let relative = taken.iter().filter(|taken| taken.is_relative);
    self
      .relative_mocks
      .extend(relative.map(|taken| taken.mock.id.to_string()));
    let mocks: Vec<_> = taken.into_iter().map(|taken| taken.mock).collect();
    let registry = self.router.registry();
    if at_run_time {
      registry.add_runtime_mocks(mocks);
    } else {
      for mock in mocks {
        self.initial_mocks.push(mock.id.to_string());
        registry.add_mock(mock);
      }
    }
    Ok(())
  }

  /// Have the router answer sockets as [`Self::current`] says, and know which
  /// mocks are for the page alone.
  fn settle(&mut self, ctx: &Ctx<'_>) -> ferrijs::js::Result<()> {
    let registry = self.router.registry();
    for id in self.socket_mocks.drain(..) {
      registry.remove_mock(&id);
    }
    self.relative_mocks.retain(|id| registry.get_mock(id).is_some());
    let mut of_sockets = Vec::new();
    for handler in &self.current {
      let handler = handler.clone().restore(ctx)?;
      if is_of_socket(&handler) {
        of_sockets.push(handler);
      }
    }
    for socket in taken(ctx, &of_sockets)? {
      let id = socket.mock.id.to_string();
      if socket.is_relative {
        self.relative_mocks.push(id.clone());
      }
      self.socket_mocks.push(id);
      registry.add_mock(socket.mock);
    }
    self.router.set_mocks_of_the_page(self.relative_mocks.clone());
    Ok(())
  }

  fn react(&mut self, on_unhandled: OnUnhandled) {
    let asks = match &on_unhandled {
      OnUnhandled::Bypass => NEVER,
      OnUnhandled::Warn | OnUnhandled::Error => NOT_FOR_ASSETS,
      OnUnhandled::Call(_) => ALWAYS,
    };
    self.asks.store(asks, Ordering::Release);
    self.on_unhandled = on_unhandled;
  }
}

fn save<'js>(ctx: &Ctx<'js>, handlers: &[Value<'js>]) -> Vec<SavedHandler> {
  handlers
    .iter()
    .map(|handler| Saved::save(ctx, handler.clone()))
    .collect()
}

fn parse_handlers<'js>(ctx: &Ctx<'js>, options: &Object<'js>) -> ferrijs::js::Result<Option<Vec<Value<'js>>>> {
  let handlers: Value<'js> = options.get("handlers")?;
  if handlers.is_undefined() || handlers.is_null() {
    return Ok(None);
  }
  let Some(handlers) = handlers.as_array() else {
    return Err(throw_named(
      ctx,
      "TypeError",
      "handlers: expected an array of request handlers",
    ));
  };
  let handlers: Vec<Value<'js>> = handlers.iter().collect::<ferrijs::js::Result<_>>()?;
  check_handlers(
    ctx,
    &handlers,
    "[MSW] Failed to apply given request handlers: invalid input. Did you forget to spread the request handlers Array?",
  )?;
  Ok(Some(handlers))
}

fn parse_on_unhandled<'js>(ctx: &Ctx<'js>, options: &Object<'js>) -> ferrijs::js::Result<Option<OnUnhandled>> {
  let given: Value<'js> = options.get("onUnhandledFrame")?;
  if given.is_undefined() || given.is_null() {
    return Ok(None);
  }
  if let Some(callback) = given.as_function() {
    return Ok(Some(OnUnhandled::Call(SavedCallback::save(ctx, callback.clone()))));
  }
  match given.as_string().and_then(|name| name.to_string().ok()).as_deref() {
    Some("bypass") => Ok(Some(OnUnhandled::Bypass)),
    Some("warn") => Ok(Some(OnUnhandled::Warn)),
    Some("error") => Ok(Some(OnUnhandled::Error)),
    _ => Err(throw_named(
      ctx,
      "TypeError",
      "onUnhandledFrame: expected 'bypass', 'warn', 'error' or a function",
    )),
  }
}

/// `defineNetworkFixture({ context, handlers, onUnhandledFrame, skipAssetRequests })`.
pub(crate) fn define_network_fixture<'js>(
  ctx: Ctx<'js>,
  #[expect(clippy::needless_pass_by_value, reason = "the engine extracts JS arguments by value")] options: Object<'js>,
) -> ferrijs::js::Result<Class<'js, NetworkFixtureJs>> {
  let context: Value<'js> = options.get("context")?;
  let Ok(context) = Class::<crate::bindings::BrowserContextJs>::from_value(&context) else {
    return Err(throw_named(&ctx, "TypeError", "context: expected a BrowserContext"));
  };
  let context = BrowserContext::clone(&context.borrow().core());
  let handlers = parse_handlers(&ctx, &options)?.unwrap_or_default();
  let on_unhandled = parse_on_unhandled(&ctx, &options)?.unwrap_or(OnUnhandled::Bypass);
  let skips_assets = options.get::<_, Option<bool>>("skipAssetRequests")?.unwrap_or(true);
  let vm = ferrijs::vm_handle(&ctx).ok_or_else(|| throw_named(&ctx, "Error", "the realm is closing"))?;

  let id = ferrijs::host::with_or_default(&ctx, |fixtures: &mut Fixtures| {
    fixtures.open.retain(|_, fixture| !fixture.context.is_closed());
    fixtures.next += 1;
    fixtures.next
  });
  let asks = Arc::new(AtomicU8::new(NEVER));
  let hook_asks = Arc::clone(&asks);
  let guard = crate::bindings::net_policy::guard(crate::bindings::net_policy::realm_policy(&ctx));
  let router = MockRouter::with_state(&context.mock_state())
    .with_net_guard(guard)
    .with_sockets()
    .with_get_answering_head(false)
    .with_assets_skipped(skips_assets)
    .with_unhandled_hook(Arc::new(move |request| {
      let is_asset = !request.is_socket && ferrimock::types::is_common_asset_url(&request.url);
      let asks = match hook_asks.load(Ordering::Acquire) {
        NEVER => false,
        NOT_FOR_ASSETS => !is_asset,
        _ => true,
      };
      let vm = vm.clone();
      Box::pin(async move {
        if !asks {
          return true;
        }
        let answered = crate::vm_with!(vm => |ctx| {
          let answered = unhandled(&ctx, id, request).await;
          answered.unwrap_or_else(|error| {
            ferrijs::uncaught::report_error(&ctx, &error);
            false
          })
        });
        answered.await.unwrap_or(false)
      })
    }));
  let mut fixture = Fixture {
    context,
    router: Arc::new(router),
    initial: save(&ctx, &handlers),
    current: save(&ctx, &handlers),
    initial_mocks: Vec::new(),
    socket_mocks: Vec::new(),
    relative_mocks: Vec::new(),
    on_unhandled: OnUnhandled::Bypass,
    asks,
    mounted: None,
  };
  fixture.react(on_unhandled);
  fixture.add(&ctx, &handlers, false)?;
  fixture.settle(&ctx)?;
  ferrijs::host::with_or_default(&ctx, |fixtures: &mut Fixtures| fixtures.open.insert(id, fixture));
  Class::instance(ctx, NetworkFixtureJs { id })
}

/// What MSW prints of a request that no handler answers.
fn message_of(request: &Unhandled) -> String {
  let url = request.url.split('#').next().unwrap_or(&request.url);
  if request.is_socket {
    return format!(
      "intercepted a WebSocket connection without a matching event handler:\n\n  \u{2022} {url}\n\nIf you still wish to \
       intercept this unhandled connection, please create an event handler for it.\nRead more: https://mswjs.io/docs/websocket"
    );
  }
  let body = match request.body.as_deref() {
    Some(body) if !body.is_empty() => format!("  \u{2022} Request body: {}\n\n", String::from_utf8_lossy(body)),
    _ => String::new(),
  };
  format!(
    "intercepted a request without a matching request handler:\n\n  \u{2022} {} {url}\n\n{body}If you still wish to \
     intercept this unhandled request, please create a request handler for it.\nRead more: \
     https://mswjs.io/docs/http/intercepting-requests",
    request.method
  )
}

fn print(ctx: &Ctx<'_>, method: &str, label: &str, message: &str) -> ferrijs::js::Result<()> {
  let console: Object<'_> = ctx.globals().get("console")?;
  let print: ferrijs::js::Function<'_> = console.get(method)?;
  print.call((This(console), format!("[MSW] {label}: {message}")))
}

/// MSW's network frame, as much of it as says what was asked.
fn frame_of<'js>(ctx: &Ctx<'js>, request: &Unhandled, message: &str) -> ferrijs::js::Result<Object<'js>> {
  let frame = Object::new(ctx.clone())?;
  let data = Object::new(ctx.clone())?;
  if request.is_socket {
    let url: ferrijs::js::Constructor<'js> = ctx.globals().get("URL")?;
    let client = Object::new(ctx.clone())?;
    client.set("url", url.construct::<_, Value<'js>>((request.url.as_str(),))?)?;
    let connection = Object::new(ctx.clone())?;
    connection.set("client", client)?;
    data.set("connection", connection)?;
    frame.set("protocol", "ws")?;
  } else {
    let init = Object::new(ctx.clone())?;
    init.set("method", request.method.as_str())?;
    if let Some(body) = request.body.as_ref().filter(|body| !body.is_empty()) {
      init.set("body", ferrijs::js::TypedArray::<u8>::new(ctx.clone(), body.clone())?)?;
    }
    let constructor: ferrijs::js::Constructor<'js> = ctx.globals().get("Request")?;
    let request: Value<'js> = constructor.construct((request.url.as_str(), init))?;
    data.set("request", request)?;
    frame.set("protocol", "http")?;
  }
  frame.set("data", data)?;
  let message = message.to_owned();
  frame.set(
    "getUnhandledMessage",
    Func::from(ferrijs::js::Async(move || {
      let message = message.clone();
      async move { message }
    })),
  )?;
  Ok(frame)
}

/// React to `request` as the fixture says. Answers whether it goes on.
async fn unhandled(ctx: &Ctx<'_>, id: u64, request: Unhandled) -> ferrijs::js::Result<bool> {
  let on_unhandled = with_fixture(ctx, id, |fixture| fixture.on_unhandled.clone())?;
  let message = message_of(&request);
  match on_unhandled {
    OnUnhandled::Bypass => Ok(true),
    OnUnhandled::Warn => {
      print(ctx, "warn", "Warning", &message)?;
      Ok(true)
    },
    OnUnhandled::Error => {
      print(ctx, "error", "Error", &message)?;
      Ok(false)
    },
    OnUnhandled::Call(callback) => {
      let argument = Object::new(ctx.clone())?;
      argument.set("frame", frame_of(ctx, &request, &message)?)?;
      let defaults = Object::new(ctx.clone())?;
      let warning = message.clone();
      defaults.set(
        "warn",
        Func::from(move |ctx: Ctx<'_>| print(&ctx, "warn", "Warning", &warning)),
      )?;
      defaults.set(
        "error",
        Func::from(move |ctx: Ctx<'_>| print(&ctx, "error", "Error", &message)),
      )?;
      argument.set("defaults", defaults)?;
      callback.call_bracketed_async(ctx, (argument,)).await?;
      Ok(true)
    },
  }
}

/// MSW's `NetworkFixture`.
#[ferrijs::class(rename = "NetworkFixture")]
pub struct NetworkFixtureJs {
  id: u64,
}

#[ferrijs::methods]
impl NetworkFixtureJs {
  /// `NetworkReadyState`: 0 for disabled, 1 for enabled.
  ///
  /// # Errors
  ///
  /// When the browser context is closed.
  #[js(get, rename = "readyState")]
  pub fn ready_state(&self, ctx: Ctx<'_>) -> ferrijs::js::Result<u8> {
    with_fixture(&ctx, self.id, |fixture| u8::from(fixture.mounted.is_some()))
  }

  /// Have the handlers answer the pages of the context.
  ///
  /// # Errors
  ///
  /// Rejects when they do already, or the routes cannot be installed.
  #[js(rename = "enable")]
  pub async fn enable(&self, ctx: Ctx<'_>) -> ferrijs::js::Result<()> {
    let id = self.id;
    let ready = with_fixture(&ctx, id, |fixture| {
      let given = (fixture.context.clone(), Arc::clone(&fixture.router));
      fixture.mounted.is_none().then_some(given)
    })?;
    let Some((context, router)) = ready else {
      return Err(throw_named(
        &ctx,
        "Error",
        "Failed to call \"enable\" on the network: already enabled",
      ));
    };
    let disposable = context.route_mock(Arc::clone(&router)).await.into_js_with(&ctx)?;
    let mounted = register_mounted_mock(&ctx, Some(context), router, disposable);
    with_fixture(&ctx, id, |fixture| fixture.mounted = Some(mounted))
  }

  /// Leave the pages of the context alone.
  ///
  /// # Errors
  ///
  /// Rejects when the handlers are not in use, or the routes cannot be removed.
  #[js(rename = "disable")]
  pub async fn disable(&self, ctx: Ctx<'_>) -> ferrijs::js::Result<()> {
    let Some(mounted) = with_fixture(&ctx, self.id, |fixture| fixture.mounted.take())? else {
      return Err(throw_named(
        &ctx,
        "Error",
        "Failed to call \"disable\" on the network: already disabled",
      ));
    };
    unregister_mounted_mock(&ctx, mounted.id);
    let disposable = Arc::clone(&mounted.disposable);
    disposable.dispose().await.into_js_with(&ctx)
  }

  /// Change the options of a network that is not enabled.
  ///
  /// # Errors
  ///
  /// When it is enabled, or an option is not one.
  #[js(rename = "configure")]
  pub fn configure<'js>(&self, ctx: Ctx<'js>, options: Object<'js>) -> ferrijs::js::Result<()> {
    if with_fixture(&ctx, self.id, |fixture| fixture.mounted.is_some())? {
      return Err(throw_named(
        &ctx,
        "Error",
        "Failed to call \"configure()\" on the network: cannot configure an already enabled network.",
      ));
    }
    if let Some(handlers) = parse_handlers(&ctx, &options)? {
      self.replace(&ctx, &handlers)?;
    }
    if let Some(on_unhandled) = parse_on_unhandled(&ctx, &options)? {
      with_fixture(&ctx, self.id, |fixture| fixture.react(on_unhandled))?;
    }
    Ok(())
  }

  /// Add handlers that come before those there are.
  ///
  /// # Errors
  ///
  /// When one of them is no handler.
  #[js(rename = "use")]
  pub fn use_handlers<'js>(&self, ctx: Ctx<'js>, handlers: Rest<Value<'js>>) -> ferrijs::js::Result<()> {
    check_handlers(
      &ctx,
      &handlers.0,
      "[MSW] Failed to call \"use()\" with the given request handlers: invalid input. Did you forget to spread the array \
       of request handlers?",
    )?;
    let mut added = save(&ctx, &handlers.0);
    with_fixture(&ctx, self.id, |fixture| {
      fixture.add(&ctx, &handlers.0, true)?;
      added.append(&mut fixture.current);
      fixture.current = added;
      fixture.settle(&ctx)
    })?
  }

  /// Remove what `use()` added. With handlers, those take the place of the
  /// initial ones.
  ///
  /// # Errors
  ///
  /// When one of them is no handler.
  #[js(rename = "resetHandlers")]
  pub fn reset_handlers<'js>(&self, ctx: Ctx<'js>, handlers: Rest<Value<'js>>) -> ferrijs::js::Result<()> {
    check_handlers(
      &ctx,
      &handlers.0,
      "[MSW] Failed to replace initial handlers during reset: invalid handlers. Did you forget to spread the handlers array?",
    )?;
    if !handlers.0.is_empty() {
      return self.replace(&ctx, &handlers.0);
    }
    with_fixture(&ctx, self.id, |fixture| {
      fixture.router.registry().reset_runtime_mocks();
      fixture.current.clone_from(&fixture.initial);
      fixture.settle(&ctx)
    })?
  }

  /// Have handlers of `{ once: true }` answer again.
  ///
  /// # Errors
  ///
  /// When the browser context is closed.
  #[js(rename = "restoreHandlers")]
  pub fn restore_handlers(&self, ctx: Ctx<'_>) -> ferrijs::js::Result<()> {
    with_fixture(&ctx, self.id, |fixture| fixture.router.registry().restore_handlers())
  }

  /// The handlers in use, the ones that come first first.
  ///
  /// # Errors
  ///
  /// When the browser context is closed.
  #[js(rename = "listHandlers")]
  pub fn list_handlers<'js>(&self, ctx: Ctx<'js>) -> ferrijs::js::Result<Vec<Value<'js>>> {
    let current = with_fixture(&ctx, self.id, |fixture| fixture.current.clone())?;
    current.into_iter().map(|handler| handler.restore(&ctx)).collect()
  }

  /// MSW's life-cycle events, which there are none of here.
  ///
  /// # Errors
  ///
  /// Always.
  #[js(get, rename = "events")]
  pub fn events<'js>(&self, ctx: Ctx<'js>, _unused: Opt<Value<'js>>) -> ferrijs::js::Result<Value<'js>> {
    Err(throw_named(
      &ctx,
      "Error",
      "network.events is not there with nativeMsw: listen to the context's 'request' and 'response' instead, or turn \
       nativeMsw off",
    ))
  }
}

impl NetworkFixtureJs {
  fn replace<'js>(&self, ctx: &Ctx<'js>, handlers: &[Value<'js>]) -> ferrijs::js::Result<()> {
    let saved = save(ctx, handlers);
    with_fixture(ctx, self.id, |fixture| {
      let registry = fixture.router.registry();
      registry.reset_runtime_mocks();
      for id in fixture.initial_mocks.drain(..) {
        registry.remove_mock(&id);
      }
      fixture.add(ctx, handlers, false)?;
      fixture.current.clone_from(&saved);
      fixture.initial = saved;
      fixture.settle(ctx)
    })?
  }
}
