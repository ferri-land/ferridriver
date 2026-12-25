//! `_android` — `QuickJS` binding for [`ferridriver::android::Android`].
//!
//! Mirrors Playwright's `client/android.ts`: `_android.devices(options?)`
//! and, on an `AndroidDevice`, `serial()`, `model()`, `shell(command)`,
//! `screenshot(options?)`, `push(file, path, options?)`,
//! `installApk(file, options?)`, `launchBrowser(options?)` and `close()`,
//! the selector actions (`wait`, `fill`, `press`, `tap`, `longTap`,
//! `drag`, `fling`, `pinchClose`, `pinchOpen`, `scroll`, `swipe`, `info`)
//! and `input`, `open(command)` with its `AndroidSocket`, `webViews()`,
//! `webView(selector, options?)` with `AndroidWebView`, the `webview` and
//! `close` events, and `waitForEvent`.
//!
//! A device is authority the realm has to hold like any other. The ADB
//! server is a host and a port, judged by the realm's network grant; a
//! file named by path is read under its read grant, and a screenshot
//! written to a path under its write grant.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ferridriver::android::{
  Android, AndroidDevice, AndroidDeviceEvent, AndroidDevicesOptions, AndroidDirection, AndroidFile, AndroidInput,
  AndroidLaunchBrowserOptions, AndroidSelector, AndroidSocket, AndroidText, AndroidWebView, AndroidWebViewSelector,
};
use ferridriver::options::Point;
use ferrijs::host::Saved as Persistent;
use ferrijs::js::{Class, Ctx, Function, Opt, Promised, Value};

use crate::bindings::convert::{FerriResultCtxExt, ms_f64_to_u64, serde_from_js, serde_to_js, type_error};
use crate::bindings::listeners::{self, Emitter, Mode, ObjectId};

#[ferrijs::class(rename = "Android")]
pub struct AndroidJs {
  inner: Android,
}

fn bag<'js, T: serde::de::DeserializeOwned + Default>(
  ctx: &Ctx<'js>,
  value: Opt<Value<'js>>,
) -> ferrijs::js::Result<T> {
  match value.0 {
    Some(value) if !value.is_undefined() && !value.is_null() => serde_from_js(ctx, value),
    _ => Ok(T::default()),
  }
}

/// Playwright's `string | Buffer` file argument: a path, read under the
/// realm's read grant, or the bytes themselves.
fn file<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> ferrijs::js::Result<AndroidFile> {
  if let Some(path) = value.as_string() {
    let path = std::path::PathBuf::from(path.to_string()?);
    ferrijs::access::check_read(ctx, &path)?;
    return Ok(AndroidFile::Path(path));
  }
  Ok(AndroidFile::Bytes(ferrijs::value::bytes_of(ctx, value, None)?))
}

/// Playwright's `string | RegExp` condition of a selector: a string is
/// the whole value, a `RegExp` its `source`.
fn text<'js>(
  ctx: &Ctx<'js>,
  selector: &ferrijs::js::Object<'js>,
  name: &str,
) -> ferrijs::js::Result<Option<AndroidText>> {
  let value: Value<'js> = selector.get(name)?;
  if value.is_undefined() || value.is_null() {
    return Ok(None);
  }
  if let Some(exact) = value.as_string() {
    return Ok(Some(AndroidText::Exact(exact.to_string()?)));
  }
  let source: Option<String> = value.as_object().map(|pattern| pattern.get("source")).transpose()?;
  source
    .map(AndroidText::Pattern)
    .map(Some)
    .ok_or_else(|| type_error(ctx, format!("selector.{name}: expected a string or a RegExp")))
}

/// Playwright: `AndroidSelector`.
fn selector<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> ferrijs::js::Result<AndroidSelector> {
  let bag = value
    .as_object()
    .ok_or_else(|| type_error(ctx, "selector: expected an object"))?;
  let nested = |name: &str| -> ferrijs::js::Result<Option<(Box<AndroidSelector>, Option<u32>)>> {
    let holder: Value<'js> = bag.get(name)?;
    let Some(holder) = holder.as_object() else {
      return Ok(None);
    };
    let inner: Value<'js> = holder.get("selector")?;
    Ok(Some((Box::new(selector(ctx, &inner)?), holder.get("maxDepth")?)))
  };
  Ok(AndroidSelector {
    checkable: bag.get("checkable")?,
    checked: bag.get("checked")?,
    clazz: text(ctx, bag, "clazz")?,
    clickable: bag.get("clickable")?,
    depth: bag.get("depth")?,
    desc: text(ctx, bag, "desc")?,
    enabled: bag.get("enabled")?,
    focusable: bag.get("focusable")?,
    focused: bag.get("focused")?,
    has_child: nested("hasChild")?.map(|(child, _)| child),
    has_descendant: nested("hasDescendant")?,
    long_clickable: bag.get("longClickable")?,
    pkg: text(ctx, bag, "pkg")?,
    res: text(ctx, bag, "res")?,
    scrollable: bag.get("scrollable")?,
    selected: bag.get("selected")?,
    text: text(ctx, bag, "text")?,
  })
}

/// The options every selector action takes some of: `timeout`, and for
/// the gestures `speed`, for `tap` `duration`, for `wait` `state`.
#[derive(serde::Deserialize, Default)]
struct ActionOptions {
  timeout: Option<f64>,
  speed: Option<f64>,
  duration: Option<f64>,
  state: Option<String>,
}

impl ActionOptions {
  fn timeout(&self) -> Option<u64> {
    self.timeout.map(ms_f64_to_u64)
  }
}

fn point<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> ferrijs::js::Result<Point> {
  serde_from_js(ctx, value)
}
#[ferrijs::methods]
impl AndroidJs {
  /// Playwright: `android.setDefaultTimeout(timeout: number): void`.
  #[js(rename = "setDefaultTimeout")]
  pub fn set_default_timeout(&self, timeout: f64) {
    self.inner.set_default_timeout(ms_f64_to_u64(timeout));
  }

  /// Playwright: `android.connect(endpoint, options?): Promise<AndroidDevice>`.
  /// Refused: the endpoint is a Playwright server.
  #[js(rename = "connect")]
  #[must_use]
  #[expect(
    clippy::unused_self,
    reason = "a JS instance method: `&self` is what makes the engine check `this` is an `Android`"
  )]
  pub fn connect<'js>(
    &self,
    ctx: Ctx<'js>,
    endpoint: String,
    _options: Opt<Value<'js>>,
  ) -> Promised<impl std::future::Future<Output = ferrijs::js::Result<()>> + 'js> {
    // The error is made when the promise is settled: one thrown now
    // would be gone from the context by then.
    Promised(async move { Android::connect(&endpoint).map(|_| ()).into_js_with(&ctx) })
  }

  /// Playwright: `android.launchServer(options?): Promise<BrowserServer>`.
  /// Refused, for the same reason.
  #[js(rename = "launchServer")]
  #[must_use]
  #[expect(
    clippy::unused_self,
    reason = "a JS instance method: `&self` is what makes the engine check `this` is an `Android`"
  )]
  pub fn launch_server<'js>(
    &self,
    ctx: Ctx<'js>,
    _options: Opt<Value<'js>>,
  ) -> Promised<impl std::future::Future<Output = ferrijs::js::Result<()>> + 'js> {
    Promised(async move { Android::launch_server().into_js_with(&ctx) })
  }

  /// Playwright: `android.devices(options?: { host?, port?,
  /// omitDriverInstall? }): Promise<AndroidDevice[]>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, a `PermissionDeniedError` when the realm's
  /// network grant refuses the ADB server's host and port, or the core error when listing devices fails.
  #[js(rename = "devices")]
  pub async fn devices<'js>(
    &self,
    ctx: Ctx<'js>,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<Vec<Class<'js, AndroidDeviceJs>>> {
    #[derive(serde::Deserialize, Default)]
    #[serde(rename_all = "camelCase")]
    struct Options {
      host: Option<String>,
      port: Option<u16>,
      omit_driver_install: Option<bool>,
    }
    let options: Options = bag(&ctx, options)?;
    if let Some(policy) = crate::bindings::net_policy::realm_policy(&ctx) {
      policy
        .check(
          options.host.as_deref().unwrap_or("127.0.0.1"),
          Some(options.port.unwrap_or(5037)),
        )
        .map_err(|denied| ferrijs::access::throw_denied(&ctx, &denied))?;
    }
    let devices = self
      .inner
      .devices(AndroidDevicesOptions {
        host: options.host,
        port: options.port,
        omit_driver_install: options.omit_driver_install,
      })
      .await
      .into_js_with(&ctx)?;
    devices
      .into_iter()
      .map(|device| crate::bindings::identity::android_device_object(&ctx, device))
      .collect()
  }
}

/// Add a listener of an event read in the VM itself.
fn add_listener<'js>(ctx: &Ctx<'js>, id: ObjectId, event: String, listener: Function<'js>, once: bool) {
  let mode = Mode { once, front: false };
  listeners::listen(ctx, Emitter::Android(id), event, listener, mode, |_, _| Box::new(|| {}));
}

/// One JS object per web view of a device, as Playwright's
/// `AndroidDevice._webViews` gives.
type ViewObjects = Rc<RefCell<Vec<(AndroidWebView, Persistent<Class<'static, AndroidWebViewJs>>)>>>;

fn view_object<'js>(
  ctx: &Ctx<'js>,
  views: &ViewObjects,
  view: AndroidWebView,
) -> ferrijs::js::Result<Class<'js, AndroidWebViewJs>> {
  let known = views
    .borrow()
    .iter()
    .find(|(known, _)| *known == view)
    .map(|(_, object)| object.clone());
  if let Some(object) = known {
    return object.restore(ctx);
  }
  let object = Class::instance(
    ctx.clone(),
    AndroidWebViewJs {
      inner: view.clone(),
      id: ObjectId::next(),
      pumping: Cell::new(false),
    },
  )?;
  let mut views = views.borrow_mut();
  views.retain(|(known, _)| !known.is_closed());
  views.push((view, Persistent::save(ctx, object.clone())));
  Ok(object)
}

/// JS truthiness of what a predicate returned.
fn truthy<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> ferrijs::js::Result<bool> {
  let boolean: Function<'js> = ctx.globals().get("Boolean")?;
  boolean.call((value,))
}

#[ferrijs::class(rename = "AndroidDevice")]
pub struct AndroidDeviceJs {
  inner: AndroidDevice,
  id: ObjectId,
  views: ViewObjects,
  pumping: Cell<bool>,
}

impl AndroidDeviceJs {
  #[must_use]
  pub fn new(inner: AndroidDevice) -> Self {
    Self {
      inner,
      id: ObjectId::next(),
      views: Rc::default(),
      pumping: Cell::new(false),
    }
  }

  /// Start delivering the device's events to its listeners, once.
  fn pump(&self, ctx: Ctx<'_>) {
    if self.pumping.replace(true) {
      return;
    }
    let mut events = self.inner.subscribe();
    let device = self.inner.clone();
    let emitter = Emitter::Android(self.id);
    let views = Rc::clone(&self.views);
    ctx.clone().spawn(async move {
      loop {
        match events.recv().await {
          Ok(AndroidDeviceEvent::WebView(view)) => {
            if let Ok(object) = view_object(&ctx, &views, view) {
              listeners::emit(&ctx, &emitter, "webview", &object.into_value());
            }
          },
          Ok(AndroidDeviceEvent::Close) => {
            let this = crate::bindings::identity::android_device_object(&ctx, device.clone())
              .map_or_else(|_| Value::new_undefined(ctx.clone()), Class::into_value);
            listeners::emit(&ctx, &emitter, "close", &this);
            return;
          },
          Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {},
          Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
        }
      }
    });
  }
}

#[ferrijs::methods]
impl AndroidDeviceJs {
  /// Playwright: `androidDevice.serial(): string`.
  #[js(rename = "serial")]
  pub fn serial(&self) -> String {
    self.inner.serial().to_owned()
  }

  /// Playwright: `androidDevice.model(): string`.
  #[js(rename = "model")]
  pub fn model(&self) -> String {
    self.inner.model().to_owned()
  }

  /// Playwright: `androidDevice.shell(command: string): Promise<Buffer>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when ADB cannot run the command.
  #[js(rename = "shell")]
  pub async fn shell(&self, ctx: Ctx<'_>, command: String) -> ferrijs::js::Result<ferrijs::js::Buffer> {
    self
      .inner
      .shell(&command)
      .await
      .into_js_with(&ctx)
      .map(ferrijs::js::Buffer)
  }

  /// Playwright: `androidDevice.screenshot(options?: { path?: string }):
  /// Promise<Buffer>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, a `PermissionDeniedError` when the realm's
  /// write grant refuses `path`, or the core error when the capture or the write fails.
  #[js(rename = "screenshot")]
  pub async fn screenshot<'js>(
    &self,
    ctx: Ctx<'js>,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Buffer> {
    #[derive(serde::Deserialize, Default)]
    struct Options {
      path: Option<std::path::PathBuf>,
    }
    let options: Options = bag(&ctx, options)?;
    if let Some(path) = &options.path {
      ferrijs::access::check_write(&ctx, path)?;
    }
    self
      .inner
      .screenshot(options.path.as_deref())
      .await
      .into_js_with(&ctx)
      .map(ferrijs::js::Buffer)
  }

  /// Playwright: `androidDevice.push(file: string | Buffer, path: string,
  /// options?: { mode?: number }): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag or a `file` that is neither a path nor
  /// bytes, a `PermissionDeniedError` when the realm's read grant refuses the path, or the core error
  /// when the push fails.
  #[js(rename = "push")]
  pub async fn push<'js>(
    &self,
    ctx: Ctx<'js>,
    source: Value<'js>,
    path: String,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    #[derive(serde::Deserialize, Default)]
    struct Options {
      mode: Option<u32>,
    }
    let options: Options = bag(&ctx, options)?;
    let source = file(&ctx, &source)?;
    self.inner.push(source, &path, options.mode).await.into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.installApk(file: string | Buffer,
  /// options?: { args?: string[] }): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag or a `file` that is neither a path nor
  /// bytes, a `PermissionDeniedError` when the realm's read grant refuses the path, or the core error
  /// when the install fails.
  #[js(rename = "installApk")]
  pub async fn install_apk<'js>(
    &self,
    ctx: Ctx<'js>,
    source: Value<'js>,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    #[derive(serde::Deserialize, Default)]
    struct Options {
      args: Option<Vec<String>>,
    }
    let options: Options = bag(&ctx, options)?;
    let source = file(&ctx, &source)?;
    self.inner.install_apk(source, options.args).await.into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.on(event: 'webview' | 'close', listener)`.
  #[js(rename = "on")]
  pub fn on<'js>(&self, ctx: Ctx<'js>, event: String, listener: Function<'js>) {
    add_listener(&ctx, self.id, event, listener, false);
    self.pump(ctx);
  }

  /// Playwright: `androidDevice.once(event, listener)`.
  #[js(rename = "once")]
  pub fn once<'js>(&self, ctx: Ctx<'js>, event: String, listener: Function<'js>) {
    add_listener(&ctx, self.id, event, listener, true);
    self.pump(ctx);
  }

  /// Playwright: `androidDevice.off(event, listener)`.
  ///
  /// # Errors
  ///
  /// Throws when a saved listener cannot be restored into this context.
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
    listener: Function<'js>,
  ) -> ferrijs::js::Result<()> {
    listeners::off(&ctx, &Emitter::Android(self.id), &event, Some(&listener))
  }

  /// Playwright: `androidDevice.waitForEvent(event, optionsOrPredicate?)`.
  /// `webview` resolves to the `AndroidWebView`, `close` to the device.
  #[js(rename = "waitForEvent")]
  pub fn wait_for_event<'js>(
    &self,
    ctx: Ctx<'js>,
    event: String,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Promised<impl std::future::Future<Output = ferrijs::js::Result<Value<'js>>> + 'js> {
    // Listening from the call, before the promise is first awaited, so no
    // event in between is missed.
    let mut events = self.inner.subscribe();
    let device = self.inner.clone();
    let views = Rc::clone(&self.views);
    let options = crate::bindings::convert::arm_now(&ctx, || {
      if event != "webview" && event != "close" {
        return Err(type_error(&ctx, format!("waitForEvent: unknown event \"{event}\"")));
      }
      let (predicate, timeout): (Option<Function<'js>>, Option<f64>) = match options.0 {
        Some(value) if value.is_function() => (value.into_function(), None),
        Some(value) if value.is_object() => {
          let bag = value.as_object().cloned();
          let predicate: Option<Function<'js>> = bag.as_ref().map(|bag| bag.get("predicate")).transpose()?.flatten();
          let timeout: Option<f64> = bag.as_ref().map(|bag| bag.get("timeout")).transpose()?.flatten();
          (predicate, timeout)
        },
        _ => (None, None),
      };
      Ok((
        predicate,
        timeout.map_or_else(|| device.default_timeout(), ms_f64_to_u64),
      ))
    });
    let closed = |ctx: &Ctx<'js>| {
      crate::bindings::convert::ferri_throw(
        ctx,
        &ferridriver::FerriError::target_closed(Some("Device is closed".into())),
      )
    };
    ferrijs::js::Promised::from(async move {
      let (predicate, timeout_ms) = options.map_err(|deferred| deferred.raise(&ctx))?;
      // A closed device shows no more web views; say so now, not at the timeout.
      if event == "webview" && device.is_closed() {
        return Err(closed(&ctx));
      }
      let accepted = |candidate: &Value<'js>| -> ferrijs::js::Result<bool> {
        match &predicate {
          Some(predicate) => truthy(&ctx, predicate.call((candidate.clone(),))?),
          None => Ok(true),
        }
      };
      let happened = async {
        loop {
          match events.recv().await {
            Ok(AndroidDeviceEvent::WebView(view)) if event == "webview" => {
              let object = view_object(&ctx, &views, view)?.into_value();
              if accepted(&object)? {
                return Ok(object);
              }
            },
            Ok(AndroidDeviceEvent::WebView(_)) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {},
            Ok(AndroidDeviceEvent::Close) if event == "close" => {
              let this = crate::bindings::identity::android_device_object(&ctx, device.clone())?.into_value();
              if accepted(&this)? {
                return Ok(this);
              }
            },
            Ok(AndroidDeviceEvent::Close) | Err(tokio::sync::broadcast::error::RecvError::Closed) => {
              return Err(closed(&ctx));
            },
          }
        }
      };
      if timeout_ms == 0 {
        return happened.await;
      }
      match tokio::time::timeout(std::time::Duration::from_millis(timeout_ms), happened).await {
        Ok(outcome) => outcome,
        Err(_) => Err(crate::bindings::convert::ferri_throw(
          &ctx,
          &ferridriver::FerriError::timeout(format!("waiting for event \"{event}\""), timeout_ms),
        )),
      }
    })
  }

  /// Playwright: `androidDevice.webViews(): AndroidWebView[]`.
  ///
  /// # Errors
  ///
  /// Throws when a web view's object cannot be created or restored in this context.
  #[js(rename = "webViews")]
  pub fn web_views<'js>(
    &self,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine hands a method its `Ctx` by value"
    )]
    ctx: Ctx<'js>,
  ) -> ferrijs::js::Result<Vec<Class<'js, AndroidWebViewJs>>> {
    self
      .inner
      .web_views()
      .into_iter()
      .map(|view| view_object(&ctx, &self.views, view))
      .collect()
  }

  /// Playwright: `androidDevice.webView(selector: { pkg?, socketName? },
  /// options?: { timeout? }): Promise<AndroidWebView>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector or options bag, or the core error when no
  /// matching web view is found in time.
  #[js(rename = "webView")]
  pub async fn web_view<'js>(
    &self,
    ctx: Ctx<'js>,
    target: Value<'js>,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<Class<'js, AndroidWebViewJs>> {
    #[derive(serde::Deserialize, Default)]
    #[serde(rename_all = "camelCase")]
    struct Target {
      pkg: Option<String>,
      socket_name: Option<String>,
    }
    let target: Target = serde_from_js(&ctx, target)?;
    let options: ActionOptions = bag(&ctx, options)?;
    let view = self
      .inner
      .web_view(
        &AndroidWebViewSelector {
          pkg: target.pkg,
          socket_name: target.socket_name,
        },
        options.timeout(),
      )
      .await
      .into_js_with(&ctx)?;
    view_object(&ctx, &self.views, view)
  }

  /// Playwright: `androidDevice.open(command: string): Promise<AndroidSocket>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the device cannot open the socket.
  #[js(rename = "open")]
  pub async fn open<'js>(&self, ctx: Ctx<'js>, command: String) -> ferrijs::js::Result<Class<'js, AndroidSocketJs>> {
    let socket = self.inner.open(&command).await.into_js_with(&ctx)?;
    Class::instance(
      ctx,
      AndroidSocketJs {
        inner: Rc::new(socket),
        id: ObjectId::next(),
        pumping: Cell::new(false),
      },
    )
  }

  /// Playwright: `androidDevice.setDefaultTimeout(timeout: number): void`.
  #[js(rename = "setDefaultTimeout")]
  pub fn set_default_timeout(&self, timeout: f64) {
    self.inner.set_default_timeout(ms_f64_to_u64(timeout));
  }

  /// Playwright: `androidDevice.input: AndroidInput`.
  ///
  /// # Errors
  ///
  /// Throws when the `AndroidInput` object cannot be created.
  #[js(get, rename = "input")]
  pub fn input<'js>(&self, ctx: Ctx<'js>) -> ferrijs::js::Result<Class<'js, AndroidInputJs>> {
    Class::instance(
      ctx,
      AndroidInputJs {
        inner: self.inner.input(),
      },
    )
  }

  /// Playwright: `androidDevice.wait(selector, options?: { state?: 'gone',
  /// timeout? }): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector or options bag or a `state` other than
  /// `'gone'`, or the core error when the wait fails or times out.
  #[js(rename = "wait")]
  pub async fn wait<'js>(
    &self,
    ctx: Ctx<'js>,
    target: Value<'js>,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let target = selector(&ctx, &target)?;
    let options: ActionOptions = bag(&ctx, options)?;
    let gone = match options.state.as_deref() {
      None => false,
      Some("gone") => true,
      Some(other) => return Err(type_error(&ctx, format!("state: expected 'gone', got '{other}'"))),
    };
    self
      .inner
      .wait(&target, gone, options.timeout())
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.fill(selector, text, options?): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector or options bag, or the core error when the
  /// action fails or times out.
  #[js(rename = "fill")]
  pub async fn fill<'js>(
    &self,
    ctx: Ctx<'js>,
    target: Value<'js>,
    text: String,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let target = selector(&ctx, &target)?;
    let options: ActionOptions = bag(&ctx, options)?;
    self
      .inner
      .fill(&target, &text, options.timeout())
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.press(selector, key, options?): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector or options bag, or the core error when the
  /// action fails or times out.
  #[js(rename = "press")]
  pub async fn press<'js>(
    &self,
    ctx: Ctx<'js>,
    target: Value<'js>,
    key: String,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let target = selector(&ctx, &target)?;
    let options: ActionOptions = bag(&ctx, options)?;
    self
      .inner
      .press(&target, &key, options.timeout())
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.tap(selector, options?: { duration?,
  /// timeout? }): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector or options bag, or the core error when the
  /// action fails or times out.
  #[js(rename = "tap")]
  pub async fn tap<'js>(&self, ctx: Ctx<'js>, target: Value<'js>, options: Opt<Value<'js>>) -> ferrijs::js::Result<()> {
    let target = selector(&ctx, &target)?;
    let options: ActionOptions = bag(&ctx, options)?;
    self
      .inner
      .tap(&target, options.duration, options.timeout())
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.longTap(selector, options?): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector or options bag, or the core error when the
  /// action fails or times out.
  #[js(rename = "longTap")]
  pub async fn long_tap<'js>(
    &self,
    ctx: Ctx<'js>,
    target: Value<'js>,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let target = selector(&ctx, &target)?;
    let options: ActionOptions = bag(&ctx, options)?;
    self.inner.long_tap(&target, options.timeout()).await.into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.drag(selector, dest, options?: { speed?,
  /// timeout? }): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector, destination point or options bag, or the
  /// core error when the drag fails or times out.
  #[js(rename = "drag")]
  pub async fn drag<'js>(
    &self,
    ctx: Ctx<'js>,
    target: Value<'js>,
    dest: Value<'js>,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let target = selector(&ctx, &target)?;
    let dest = point(&ctx, dest)?;
    let options: ActionOptions = bag(&ctx, options)?;
    self
      .inner
      .drag(&target, dest, options.speed, options.timeout())
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.fling(selector, direction, options?): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector or options bag, or the core error for an
  /// unknown `direction` or when the gesture fails or times out.
  #[js(rename = "fling")]
  pub async fn fling<'js>(
    &self,
    ctx: Ctx<'js>,
    target: Value<'js>,
    direction: String,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let target = selector(&ctx, &target)?;
    let direction = AndroidDirection::parse(&direction).into_js_with(&ctx)?;
    let options: ActionOptions = bag(&ctx, options)?;
    self
      .inner
      .fling(&target, direction, options.speed, options.timeout())
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.pinchClose(selector, percent, options?): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector or options bag, or the core error when the
  /// action fails or times out.
  #[js(rename = "pinchClose")]
  pub async fn pinch_close<'js>(
    &self,
    ctx: Ctx<'js>,
    target: Value<'js>,
    percent: f64,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let target = selector(&ctx, &target)?;
    let options: ActionOptions = bag(&ctx, options)?;
    self
      .inner
      .pinch_close(&target, percent, options.speed, options.timeout())
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.pinchOpen(selector, percent, options?): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector or options bag, or the core error when the
  /// action fails or times out.
  #[js(rename = "pinchOpen")]
  pub async fn pinch_open<'js>(
    &self,
    ctx: Ctx<'js>,
    target: Value<'js>,
    percent: f64,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let target = selector(&ctx, &target)?;
    let options: ActionOptions = bag(&ctx, options)?;
    self
      .inner
      .pinch_open(&target, percent, options.speed, options.timeout())
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.scroll(selector, direction, percent,
  /// options?): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector or options bag, or the core error for an
  /// unknown `direction` or when the gesture fails or times out.
  #[js(rename = "scroll")]
  pub async fn scroll<'js>(
    &self,
    ctx: Ctx<'js>,
    target: Value<'js>,
    direction: String,
    percent: f64,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let target = selector(&ctx, &target)?;
    let direction = AndroidDirection::parse(&direction).into_js_with(&ctx)?;
    let options: ActionOptions = bag(&ctx, options)?;
    self
      .inner
      .scroll(&target, direction, percent, options.speed, options.timeout())
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.swipe(selector, direction, percent,
  /// options?): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector or options bag, or the core error for an
  /// unknown `direction` or when the gesture fails or times out.
  #[js(rename = "swipe")]
  pub async fn swipe<'js>(
    &self,
    ctx: Ctx<'js>,
    target: Value<'js>,
    direction: String,
    percent: f64,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let target = selector(&ctx, &target)?;
    let direction = AndroidDirection::parse(&direction).into_js_with(&ctx)?;
    let options: ActionOptions = bag(&ctx, options)?;
    self
      .inner
      .swipe(&target, direction, percent, options.speed, options.timeout())
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `androidDevice.info(selector): Promise<AndroidElementInfo>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed selector, or the core error when the lookup fails.
  #[js(rename = "info")]
  pub async fn info<'js>(&self, ctx: Ctx<'js>, target: Value<'js>) -> ferrijs::js::Result<Value<'js>> {
    let target = selector(&ctx, &target)?;
    let info = self.inner.info(&target).await.into_js_with(&ctx)?;
    serde_to_js(&ctx, &info)
  }
  /// Playwright: `androidDevice.launchBrowser(options?: BrowserContextOptions
  /// & { pkg?: string, args?: string[] }): Promise<BrowserContext>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, a `PermissionDeniedError` when a path the
  /// context options name is outside the realm's grants, or the core error when the browser cannot be
  /// launched.
  #[js(rename = "launchBrowser")]
  pub async fn launch_browser<'js>(&self, ctx: Ctx<'js>, options: Opt<Value<'js>>) -> ferrijs::js::Result<Value<'js>> {
    #[derive(serde::Deserialize, Default)]
    struct Launch {
      pkg: Option<String>,
      #[serde(default)]
      args: Vec<String>,
    }
    let (launch, mut context) = match options.0 {
      Some(value) if !value.is_undefined() && !value.is_null() => (serde_from_js::<Launch>(&ctx, value.clone())?, {
        let options = serde_from_js::<crate::bindings::browser::JsBrowserContextOptions>(&ctx, value)?.into_core();
        crate::bindings::convert::check_context_paths(&ctx, &options)?;
        options
      }),
      _ => (
        Launch::default(),
        ferridriver::options::BrowserContextOptions::default(),
      ),
    };
    // A device has one context, so its proxy is the browser's.
    let proxy = context.proxy.take();
    let context = self
      .inner
      .launch_browser(AndroidLaunchBrowserOptions {
        pkg: launch.pkg,
        args: launch.args,
        proxy,
        context,
      })
      .await
      .into_js_with(&ctx)?;
    ferrijs::js::IntoJs::into_js(crate::bindings::identity::context_object(&ctx, context)?, &ctx)
  }

  /// Playwright: `androidDevice.close(): Promise<void>`.
  #[js(rename = "close")]
  pub async fn close(&self) {
    self.inner.close().await;
  }
}

/// Playwright: `AndroidWebView`.
#[ferrijs::class(rename = "AndroidWebView")]
pub struct AndroidWebViewJs {
  inner: AndroidWebView,
  id: ObjectId,
  pumping: Cell<bool>,
}

impl AndroidWebViewJs {
  fn listen<'js>(&self, ctx: Ctx<'js>, event: String, listener: Function<'js>, once: bool) {
    add_listener(&ctx, self.id, event, listener, once);
    if self.pumping.replace(true) {
      return;
    }
    let view = self.inner.clone();
    let emitter = Emitter::Android(self.id);
    ctx.clone().spawn(async move {
      view.closed().await;
      listeners::emit(&ctx, &emitter, "close", &Value::new_undefined(ctx.clone()));
    });
  }
}

#[ferrijs::methods]
impl AndroidWebViewJs {
  /// Playwright: `androidWebView.pid(): number`.
  #[js(rename = "pid")]
  pub fn pid(&self) -> i64 {
    self.inner.pid()
  }

  /// Playwright: `androidWebView.pkg(): string`.
  #[js(rename = "pkg")]
  pub fn pkg(&self) -> String {
    self.inner.pkg().to_owned()
  }

  /// Playwright: `androidWebView.page(): Promise<Page>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the web view's page cannot be attached.
  #[js(rename = "page")]
  pub async fn page<'js>(&self, ctx: Ctx<'js>) -> ferrijs::js::Result<Class<'js, crate::bindings::page::PageJs>> {
    let page = self.inner.page().await.into_js_with(&ctx)?;
    crate::bindings::identity::page_object(&ctx, page)
  }

  /// Playwright: `androidWebView.on('close', listener)`.
  #[js(rename = "on")]
  pub fn on<'js>(&self, ctx: Ctx<'js>, event: String, listener: Function<'js>) {
    self.listen(ctx, event, listener, false);
  }

  /// Playwright: `androidWebView.once('close', listener)`.
  #[js(rename = "once")]
  pub fn once<'js>(&self, ctx: Ctx<'js>, event: String, listener: Function<'js>) {
    self.listen(ctx, event, listener, true);
  }

  /// Playwright: `androidWebView.off('close', listener)`.
  ///
  /// # Errors
  ///
  /// Throws when a saved listener cannot be restored into this context.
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
    listener: Function<'js>,
  ) -> ferrijs::js::Result<()> {
    listeners::off(&ctx, &Emitter::Android(self.id), &event, Some(&listener))
  }
}

/// Playwright: `AndroidSocket`, a connection `androidDevice.open` made.
#[ferrijs::class(rename = "AndroidSocket")]
pub struct AndroidSocketJs {
  inner: Rc<AndroidSocket>,
  id: ObjectId,
  pumping: Cell<bool>,
}

impl AndroidSocketJs {
  /// What the device sent is held until the first listener asks, then
  /// delivered in order: `data` a chunk at a time, `close` at the end.
  fn listen<'js>(&self, ctx: Ctx<'js>, event: String, listener: Function<'js>, once: bool) {
    add_listener(&ctx, self.id, event, listener, once);
    if self.pumping.replace(true) {
      return;
    }
    let socket = Rc::clone(&self.inner);
    let emitter = Emitter::Android(self.id);
    ctx.clone().spawn(async move {
      while let Some(chunk) = socket.next_data().await {
        if let Ok(data) = ferrijs::js::IntoJs::into_js(ferrijs::js::Buffer(chunk), &ctx) {
          listeners::emit(&ctx, &emitter, "data", &data);
        }
      }
      listeners::emit(&ctx, &emitter, "close", &Value::new_undefined(ctx.clone()));
    });
  }
}

#[ferrijs::methods]
impl AndroidSocketJs {
  /// Playwright: `androidSocket.write(data: Buffer): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `data` is not a buffer source, or the core error when the write
  /// fails.
  #[js(rename = "write")]
  pub async fn write<'js>(&self, ctx: Ctx<'js>, data: Value<'js>) -> ferrijs::js::Result<()> {
    let data = ferrijs::value::bytes_of(&ctx, &data, None)?;
    self.inner.write(&data).await.into_js_with(&ctx)
  }

  /// Playwright: `androidSocket.close(): Promise<void>`.
  #[js(rename = "close")]
  pub async fn close(&self) {
    self.inner.close().await;
  }

  /// Playwright: `androidSocket.on(event: 'data' | 'close', listener)`.
  #[js(rename = "on")]
  pub fn on<'js>(&self, ctx: Ctx<'js>, event: String, listener: Function<'js>) {
    self.listen(ctx, event, listener, false);
  }

  /// Playwright: `androidSocket.once(event, listener)`.
  #[js(rename = "once")]
  pub fn once<'js>(&self, ctx: Ctx<'js>, event: String, listener: Function<'js>) {
    self.listen(ctx, event, listener, true);
  }

  /// Playwright: `androidSocket.off(event, listener)`.
  ///
  /// # Errors
  ///
  /// Throws when a saved listener cannot be restored into this context.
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
    listener: Function<'js>,
  ) -> ferrijs::js::Result<()> {
    listeners::off(&ctx, &Emitter::Android(self.id), &event, Some(&listener))
  }
}

/// Playwright: `AndroidInput`, reached as `androidDevice.input`.
#[ferrijs::class(rename = "AndroidInput")]
pub struct AndroidInputJs {
  inner: AndroidInput,
}

#[ferrijs::methods]
impl AndroidInputJs {
  /// Playwright: `androidInput.type(text: string): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the device refuses the input.
  #[js(rename = "type")]
  pub async fn type_text(&self, ctx: Ctx<'_>, text: String) -> ferrijs::js::Result<()> {
    self.inner.type_text(&text).await.into_js_with(&ctx)
  }

  /// Playwright: `androidInput.press(key: AndroidKey): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the device refuses the input.
  #[js(rename = "press")]
  pub async fn press(&self, ctx: Ctx<'_>, key: String) -> ferrijs::js::Result<()> {
    self.inner.press(&key).await.into_js_with(&ctx)
  }

  /// Playwright: `androidInput.tap(point: { x, y }): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed point, or the core error when the tap fails.
  #[js(rename = "tap")]
  pub async fn tap<'js>(&self, ctx: Ctx<'js>, at: Value<'js>) -> ferrijs::js::Result<()> {
    let at = point(&ctx, at)?;
    self.inner.tap(at).await.into_js_with(&ctx)
  }

  /// Playwright: `androidInput.swipe(from, segments, steps): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed point or segment list, or the core error when the swipe
  /// fails.
  #[js(rename = "swipe")]
  pub async fn swipe<'js>(
    &self,
    ctx: Ctx<'js>,
    from: Value<'js>,
    segments: Value<'js>,
    steps: u32,
  ) -> ferrijs::js::Result<()> {
    let from = point(&ctx, from)?;
    let segments: Vec<Point> = serde_from_js(&ctx, segments)?;
    self.inner.swipe(from, &segments, steps).await.into_js_with(&ctx)
  }

  /// Playwright: `androidInput.drag(from, to, steps): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed point, or the core error when the drag fails.
  #[js(rename = "drag")]
  pub async fn drag<'js>(
    &self,
    ctx: Ctx<'js>,
    from: Value<'js>,
    to: Value<'js>,
    steps: u32,
  ) -> ferrijs::js::Result<()> {
    let from = point(&ctx, from)?;
    let to = point(&ctx, to)?;
    self.inner.drag(from, to, steps).await.into_js_with(&ctx)
  }
}

/// Install the `_android` global, Playwright's `playwright._android`.
///
/// # Errors
///
/// When defining a class or setting the `_android` global fails.
pub fn install_android(ctx: &Ctx<'_>) -> ferrijs::js::Result<()> {
  Class::<AndroidJs>::define(&ctx.globals())?;
  Class::<AndroidDeviceJs>::define(&ctx.globals())?;
  Class::<AndroidInputJs>::define(&ctx.globals())?;
  Class::<AndroidWebViewJs>::define(&ctx.globals())?;
  Class::<AndroidSocketJs>::define(&ctx.globals())?;
  ctx.globals().set(
    "_android",
    Class::instance(ctx.clone(), AndroidJs { inner: Android::new() })?,
  )?;
  crate::bindings::runtime::mirror_global(ctx, "_android")
}
