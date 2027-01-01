//! `BrowserType` — Playwright-shaped factory for launching and
//! connecting to browsers.
//!
//! Mirrors `packages/playwright-core/src/client/browserType.ts`.
//! Three top-level `BrowserType` instances are exposed via the
//! [`chromium`], [`firefox`], and [`webkit`] free functions; each
//! carries its own `name()` / `executable_path()` plus the shared
//! plumbing for launch and connect.
//!
//! ```no_run
//! # use ferridriver::prelude::*;
//! # async fn example(browser: Browser, context: BrowserContext, page: Page, locator: Locator, frame: Frame) -> Result<()> {
//! use ferridriver::{chromium, firefox, webkit};
//!
//! let browser = chromium().launch().await?;
//! let firefox_browser = firefox().launch().await?;
//! # Ok(())
//! # }
//! ```
//!
//! The Chromium factory accepts an optional
//! [`crate::options::BrowserTypeOptions`] that
//! switches the wire transport — `chromium()` defaults to CDP-pipe;
//! `chromium_with(BrowserTypeOptions { transport: Some(Ws), .. })`
//! drives CDP over WebSocket. This is an explicit ferridriver
//! extension over Playwright's pipe-only `chromium`.

use ferridriver_product::{Feature, Support};
use std::path::Path;

use crate::action::Action;
use crate::backend::BackendKind;
use crate::browser::Browser;
use crate::context::BrowserContext;
use crate::error::Result;
use crate::options::{
  BrowserKind, BrowserTypeOptions, ChromiumTransport, ConnectOptions, ConnectOverCdpOptions, LaunchOptions,
  LaunchPersistentContextOptions, LaunchPlan,
};
use crate::state::{BrowserState, ConnectMode};

/// Playwright-shaped browser factory. Construct via [`chromium`] /
/// [`firefox`] / [`webkit`] (top-level free functions in this crate)
/// or [`BrowserType::chromium_with`] for the Chromium transport
/// override.
///
/// `Copy` because the type is just two enum tags — keeping it copy
/// lets callers write `chromium().launch()` without having to
/// bind the factory to a `let` first when reusing it across multiple
/// launches.
#[derive(Debug, Clone, Copy)]
pub struct BrowserType {
  kind: BrowserKind,
  transport: Option<ChromiumTransport>,
  backend: Option<BackendKind>,
}

impl BrowserType {
  /// The type of `kind`, driven the way it is by default. Launching one this
  /// crate was built without fails.
  #[must_use]
  pub const fn of(kind: BrowserKind) -> Self {
    Self {
      kind,
      transport: None,
      backend: None,
    }
  }

  /// Construct a Chromium `BrowserType`. Equivalent to the top-level
  /// [`chromium`] function. Defaults to the CDP-pipe transport.
  #[must_use]
  pub fn chromium() -> Self {
    Self::of(BrowserKind::Chromium)
  }

  /// Construct a Chromium `BrowserType` with explicit
  /// [`BrowserTypeOptions`]. `transport: Some(Ws)` switches to the
  /// CDP-over-WebSocket backend (`CdpWs`) instead of the pipe default.
  #[must_use]
  pub fn chromium_with(opts: &BrowserTypeOptions) -> Self {
    Self {
      kind: BrowserKind::Chromium,
      transport: opts.transport,
      backend: None,
    }
  }

  /// Construct a Firefox `BrowserType`. Equivalent to the top-level
  /// [`firefox`] function.
  #[cfg(feature = "firefox")]
  #[must_use]
  pub fn firefox() -> Self {
    Self::of(BrowserKind::Firefox)
  }

  /// Construct a `WebKit` `BrowserType`. Equivalent to the top-level [`webkit`] function.
  #[cfg(feature = "webkit")]
  #[must_use]
  pub fn webkit() -> Self {
    Self::of(BrowserKind::WebKit)
  }

  #[cfg(feature = "webdriver")]
  #[must_use]
  pub fn safari() -> Self {
    Self::of(BrowserKind::Safari)
  }

  #[cfg(feature = "webdriver")]
  #[must_use]
  pub fn ladybird() -> Self {
    Self::of(BrowserKind::Ladybird)
  }

  #[must_use]
  pub fn lightpanda() -> Self {
    Self::of(BrowserKind::Lightpanda)
  }

  #[must_use]
  pub fn blood_browser() -> Self {
    Self::of(BrowserKind::BloodBrowser)
  }

  /// Rust-only escape hatch used by the test runner to pin both the
  /// product and the wire backend explicitly. NOT exposed in the JS
  /// bindings — it's intended for the test scaffolding that needs to
  /// hold `BrowserKind::Chromium + BackendKind::CdpWs` (etc.) without
  /// going through `chromium_with({ transport: Ws })`.
  #[must_use]
  pub fn with_backend(kind: BrowserKind, backend: BackendKind) -> Self {
    let transport = match (kind, backend) {
      (BrowserKind::Chromium, BackendKind::CdpWs) => Some(ChromiumTransport::Ws),
      (BrowserKind::Chromium, BackendKind::CdpPipe) => Some(ChromiumTransport::Pipe),
      _ => None,
    };
    Self {
      kind,
      transport,
      backend: Some(backend),
    }
  }

  /// The type a browser launched as `kind` over `backend` answers
  /// `browser.browserType()` with: `kind` when it can run on `backend`,
  /// otherwise the product `backend` implies (a connection that never
  /// named one).
  pub(crate) fn launched(kind: BrowserKind, backend: BackendKind) -> Self {
    match crate::options::BrowserSelection::resolve(Some(kind), Some(backend)) {
      Ok(selection) => Self::with_backend(selection.browser, selection.backend),
      Err(_) => Self::for_backend(backend),
    }
  }

  /// The type a browser reached some other way (a test runner's own
  /// launch) answers `browser.browserType()` with, from its protocol.
  pub(crate) fn for_backend(backend: BackendKind) -> Self {
    let kind = match backend {
      BackendKind::CdpPipe | BackendKind::CdpWs => BrowserKind::Chromium,
      BackendKind::Juggler | BackendKind::Bidi => BrowserKind::Firefox,
      BackendKind::WebKit => BrowserKind::WebKit,
      BackendKind::WebDriver => BrowserKind::Safari,
    };
    Self::with_backend(kind, backend)
  }

  /// Playwright `BrowserType.name()` — `"chromium"` / `"firefox"` /
  /// `"webkit"`.
  #[must_use]
  pub fn name(self) -> &'static str {
    self.kind.name()
  }

  /// Underlying [`BrowserKind`].
  #[must_use]
  pub fn kind(self) -> BrowserKind {
    self.kind
  }

  /// Whether a browser of this type can do this, and if not why and what
  /// to do instead. What depends on how one is started, such as whether it
  /// has a window, is for [`crate::Browser::support`] to say.
  ///
  /// ```
  /// use ferridriver::{Feature, Support, firefox};
  ///
  /// assert!(matches!(firefox().support(Feature::CdpSession), Support::No { .. }));
  /// ```
  #[must_use]
  pub fn support(self, feature: Feature) -> Support {
    self.kind.support(self.protocol(), feature)
  }

  /// Whether a browser of this type can do this.
  #[must_use]
  pub fn supports(self, feature: Feature) -> bool {
    self.support(feature).is_offered()
  }

  /// [`Self::support`] as an error.
  ///
  /// # Errors
  ///
  /// [`FerriError::Unsupported`](crate::FerriError::Unsupported), with why
  /// and what to do instead.
  pub fn require(self, feature: Feature) -> crate::error::Result<()> {
    self.kind.require(self.protocol(), feature)
  }

  /// The protocol it is driven over unless an option says otherwise.
  #[must_use]
  pub fn protocol(self) -> crate::backend::Protocol {
    self.backend.unwrap_or_else(|| self.kind.default_backend()).protocol()
  }

  /// Path where ferridriver expects to find a bundled browser
  /// executable. Mirrors Playwright's `BrowserType.executablePath()`.
  /// Returns `None` if no bundled binary is available for this
  /// product on the current platform.
  #[must_use]
  pub fn executable_path(self) -> Option<std::path::PathBuf> {
    match self.kind {
      #[cfg(feature = "firefox")]
      BrowserKind::Firefox if self.backend.is_none_or(|backend| backend == BackendKind::Juggler) => {
        crate::backend::juggler::launcher::locate_binary().ok()
      },
      BrowserKind::Firefox => std::env::var("FIREFOX_PATH")
        .ok()
        .map(std::path::PathBuf::from)
        .or_else(|| crate::state::detect_firefox().ok().map(std::path::PathBuf::from)),
      BrowserKind::Chromium => Some(std::path::PathBuf::from(crate::state::resolve_chromium(true))),
      #[cfg(feature = "webkit")]
      BrowserKind::WebKit => crate::backend::webkit::locate_binary().ok(),
      #[cfg(not(feature = "webkit"))]
      BrowserKind::WebKit => None,
      BrowserKind::Safari => {
        cfg!(target_os = "macos").then(|| std::path::PathBuf::from("/Applications/Safari.app/Contents/MacOS/Safari"))
      },
      BrowserKind::Ladybird => crate::state::detect_ladybird().ok().map(std::path::PathBuf::from),
      BrowserKind::Lightpanda => crate::state::detect_lightpanda().ok().map(std::path::PathBuf::from),
      BrowserKind::BloodBrowser => crate::state::detect_blood_browser().ok().map(std::path::PathBuf::from),
    }
  }

  /// Playwright: `browserType.launch(options?) -> Browser`.
  ///
  /// ```no_run
  /// # use ferridriver::prelude::*;
  /// # async fn example(browser: Browser, context: BrowserContext, page: Page, locator: Locator, frame: Frame) -> Result<()> {
  /// let browser = chromium().launch().headless(false).slow_mo(50).await?;
  /// # Ok(())
  /// # }
  /// ```
  ///
  /// # Errors
  ///
  /// Returns an error if the browser process fails to start.
  #[track_caller]
  pub fn launch(self) -> Action<'static, LaunchOptions, Browser> {
    Action::new(move |options| Box::pin(self.launch_with_resources(options, None)))
  }

  pub(crate) async fn launch_with_resources(
    self,
    options: LaunchOptions,
    resources: Option<&crate::BrowserResources>,
  ) -> Result<Browser> {
    let mut plan = LaunchPlan::from_public(self.kind, self.transport, options)?;
    plan.backend = crate::options::BrowserSelection::resolve(Some(self.kind), self.backend.or(Some(plan.backend)))?
      .for_channel(plan.channel.as_deref())
      .backend;
    let state = BrowserState::with_plan(ConnectMode::Launch, plan)
      .start_owned(resources)?
      .await?;
    Browser::from_ready_state(state, "default", self).await
  }

  /// Playwright: `browserType.connect(wsEndpoint, options?) -> Browser`.
  ///
  /// A `ws://` endpoint uses the product's native protocol. An HTTP endpoint
  /// is treated as a W3C `WebDriver` server, using `BiDi` when advertised and
  /// Classic otherwise. `capabilities.webSocketUrl` explicitly selects either
  /// protocol; Safari defaults to Classic.
  ///
  /// # Errors
  ///
  /// Returns an error if the WebSocket handshake fails.
  #[track_caller]
  pub fn connect(self, ws_endpoint: impl Into<String>) -> Action<'static, ConnectOptions, Browser> {
    let endpoint = ws_endpoint.into();
    Action::new(move |options| Box::pin(async move { self.connect_with_resources(&endpoint, options, None).await }))
  }

  pub(crate) async fn connect_with_resources(
    self,
    ws_endpoint: &str,
    options: ConnectOptions,
    resources: Option<&crate::BrowserResources>,
  ) -> Result<Browser> {
    // Lightpanda and blood-browser serve CDP, whose HTTP endpoint is a discovery
    // page, not a WebDriver server.
    if (ws_endpoint.starts_with("http://") || ws_endpoint.starts_with("https://"))
      && !matches!(self.kind, BrowserKind::Lightpanda | BrowserKind::BloodBrowser)
    {
      if self.kind == BrowserKind::WebKit {
        return Err(crate::error::FerriError::unavailable(
          "Playwright WebKit cannot connect through WebDriver; use safari().connect() for real Safari",
        ));
      }
      #[cfg(feature = "webdriver")]
      let on_android = {
        use crate::backend::webdriver::capabilities;
        capabilities::is_appium_chrome(&capabilities::asked(options.capabilities.as_ref())?)
      };
      #[cfg(not(feature = "webdriver"))]
      let on_android = false;
      let plan = LaunchPlan {
        backend: if self.kind == BrowserKind::Chromium && on_android {
          BackendKind::CdpWs
        } else if self.kind == BrowserKind::Safari {
          BackendKind::WebDriver
        } else {
          BackendKind::Bidi
        },
        kind: self.kind,
        ws_endpoint: Some(ws_endpoint.to_string()),
        default_viewport: None,
        slow_mo: options.slow_mo,
        ..LaunchPlan::default()
      };
      let browser_name = match self.kind {
        BrowserKind::Chromium => "chrome",
        BrowserKind::Firefox => "firefox",
        BrowserKind::WebKit | BrowserKind::Safari => "safari",
        BrowserKind::Ladybird => "ladybird",
        BrowserKind::Lightpanda => "lightpanda",
        BrowserKind::BloodBrowser => "blood-browser",
      };
      let mode = ConnectMode::WebDriver {
        endpoint: ws_endpoint.to_string(),
        browser_name: browser_name.to_string(),
        protocol: crate::backend::WebDriverProtocol::from_backend(self.backend),
        capabilities: options.capabilities,
        headers: options.headers,
        timeout: options.timeout,
      };
      let state = BrowserState::with_plan(mode, plan).start_owned(resources)?.await?;
      return Browser::from_ready_state(state, "default", self).await;
    }
    if matches!(
      self.kind,
      BrowserKind::Firefox | BrowserKind::Safari | BrowserKind::Ladybird
    ) {
      let plan = LaunchPlan {
        backend: BackendKind::Bidi,
        kind: self.kind,
        ws_endpoint: Some(ws_endpoint.to_string()),
        connection_headers: options.headers,
        timeout: options.timeout,
        slow_mo: options.slow_mo,
        ..LaunchPlan::default()
      };
      let state = BrowserState::with_plan(ConnectMode::ConnectUrl(ws_endpoint.to_string()), plan)
        .start_owned(resources)?
        .await?;
      return Browser::from_ready_state(state, "default", self).await;
    }
    let cdp_opts = ConnectOverCdpOptions {
      headers: options.headers,
      slow_mo: options.slow_mo,
      timeout: options.timeout,
      artifacts_dir: None,
      no_defaults: false,
      is_local: None,
    };
    self
      .connect_over_cdp_with_resources(ws_endpoint, cdp_opts, resources)
      .await
  }

  /// Playwright: `browserType.connectOverCDP(endpointURL, options?) -> Browser`.
  /// Chromium, and blood-browser, which speaks its protocol.
  ///
  /// # Errors
  ///
  /// Returns an error if the WebSocket handshake fails or the product
  /// is another.
  #[track_caller]
  pub fn connect_over_cdp(self, endpoint_url: impl Into<String>) -> Action<'static, ConnectOverCdpOptions, Browser> {
    let endpoint = endpoint_url.into();
    Action::new(move |options| {
      Box::pin(async move { self.connect_over_cdp_with_resources(&endpoint, options, None).await })
    })
  }

  pub(crate) async fn connect_over_cdp_with_resources(
    self,
    endpoint_url: &str,
    options: ConnectOverCdpOptions,
    resources: Option<&crate::BrowserResources>,
  ) -> Result<Browser> {
    if !matches!(self.kind, BrowserKind::Chromium | BrowserKind::BloodBrowser) {
      return Err(self.kind.refused(self.protocol(), Feature::CdpSession));
    }
    let plan = LaunchPlan {
      backend: BackendKind::CdpWs,
      kind: self.kind,
      ws_endpoint: Some(endpoint_url.to_string()),
      connection_headers: options.headers,
      timeout: options.timeout,
      slow_mo: options.slow_mo,
      downloads_path: options.artifacts_dir.clone(),
      traces_dir: options.artifacts_dir,
      no_defaults: options.no_defaults,
      is_local: options.is_local,
      default_viewport: None,
      ..LaunchPlan::default()
    };
    let state = BrowserState::with_plan(ConnectMode::ConnectUrl(endpoint_url.to_string()), plan)
      .start_owned(resources)?
      .await?;
    Browser::from_ready_state(state, "default", self).await
  }

  /// The default context of a Chromium reached over CDP, as the thing its
  /// caller closes: closing it ends the connection. What Playwright's
  /// `androidDevice.launchBrowser` returns, the device's one context.
  pub(crate) async fn connect_persistent_over_cdp(
    endpoint_url: &str,
    context: crate::options::BrowserContextOptions,
    remote_downloads: Option<crate::download::RemoteDownloads>,
  ) -> Result<BrowserContext> {
    let context = context.checked()?;
    let plan = LaunchPlan {
      backend: BackendKind::CdpWs,
      kind: BrowserKind::Chromium,
      ws_endpoint: Some(endpoint_url.to_string()),
      default_viewport: None,
      ..LaunchPlan::default()
    };
    let mut state = BrowserState::with_plan(ConnectMode::ConnectUrl(endpoint_url.to_string()), plan);
    state.persistent_context = true;
    let state = state.start_owned(None)?.await?;
    let browser = Browser::from_ready_state(
      state,
      "default",
      Self::with_backend(BrowserKind::Chromium, BackendKind::CdpWs),
    )
    .await?;
    let default_ctx = browser.default_context();
    let composite = default_ctx.key.to_composite();
    if let Some(remote) = remote_downloads {
      let state = browser.state().read().await;
      state
        .page_open_plan(&default_ctx.key)?
        .browser
        .set_remote_downloads(remote);
    }
    if let Some(rv) = context.record_video.clone() {
      browser.state().read().await.set_record_video(&composite, rv);
    }
    browser.state().read().await.set_context_options(&composite, context);
    Ok(default_ctx)
  }

  /// Playwright: `browserType.launchPersistentContext(userDataDir, options?) -> BrowserContext`.
  /// Launches a browser whose default context shares storage with the
  /// supplied user-data directory and applies the provided
  /// `BrowserContextOptions` to that default context. Returns the
  /// default `BrowserContext`; closing the returned context (or the
  /// underlying browser) terminates the launch.
  ///
  /// # Errors
  ///
  /// Returns an error if the browser process fails to start.
  #[track_caller]
  pub fn launch_persistent_context(
    self,
    user_data_dir: impl Into<std::path::PathBuf>,
  ) -> Action<'static, LaunchPersistentContextOptions, BrowserContext> {
    let dir = user_data_dir.into();
    Action::new(move |options| {
      Box::pin(async move { Box::pin(self.launch_persistent_context_with_resources(&dir, options, None)).await })
    })
  }

  pub(crate) async fn launch_persistent_context_with_resources(
    &self,
    user_data_dir: &Path,
    options: LaunchPersistentContextOptions,
    resources: Option<&crate::BrowserResources>,
  ) -> Result<BrowserContext> {
    let LaunchPersistentContextOptions { launch, context } = options;
    let context = context.checked()?;
    for cert in context.client_certificates.iter().flatten() {
      cert.validate()?;
    }
    let mut plan = LaunchPlan::from_public(self.kind, self.transport, launch)?;
    let without_window = plan.headless.then_some(ferridriver_product::lacks::WITHOUT_WINDOW);
    crate::backend::Session::new(self.kind, self.protocol(), without_window).require_options(&context)?;
    if context.viewport.is_maximized() {
      plan.default_viewport = None;
      plan.maximized_viewport = true;
    }
    plan.trust.any_certificate = context.ignore_https_errors == Some(true);
    if !plan.trust.any_certificate {
      plan.trust.ca_certs.clone_from(&context.ca_certs);
    }
    plan.backend = crate::options::BrowserSelection::resolve(Some(self.kind), self.backend.or(Some(plan.backend)))?
      .for_channel(plan.channel.as_deref())
      .backend;
    // Playwright's `''`: a profile of its own that goes with the browser.
    let temporary = user_data_dir.as_os_str().is_empty().then(|| {
      let mut name = tempfile::Builder::new();
      name.prefix("ferridriver-profile-").tempdir()
    });
    let temporary = temporary.transpose()?;
    let user_data_dir = temporary.as_ref().map_or(user_data_dir, tempfile::TempDir::path);
    plan.user_data_dir = Some(user_data_dir.to_string_lossy().into_owned());
    let mut state = BrowserState::with_plan(ConnectMode::Launch, plan);
    state.persistent_context = true;
    state.temporary_profile = temporary.map(crate::backend::async_tempdir::AsyncTempDir::new);
    let state = state.start_owned(resources)?.await?;
    let browser = Browser::from_ready_state(state, "default", *self).await?;
    let default_ctx = browser.default_context();
    // Persist the options bag against the composite key for the
    // default context so subsequent `new_page()` calls in the
    // persistent context honour every field.
    let composite = default_ctx.key.to_composite();
    if let Some(rv) = context.record_video.clone() {
      browser.state().read().await.set_record_video(&composite, rv);
    }
    browser.state().read().await.set_context_options(&composite, context);
    Ok(default_ctx)
  }
}

/// Playwright top-level `chromium` accessor —
/// `packages/playwright-core/src/client/playwright.ts`.
#[must_use]
pub fn chromium() -> BrowserType {
  BrowserType::chromium()
}

/// Playwright top-level `firefox` accessor.
#[must_use]
#[cfg(feature = "firefox")]
pub fn firefox() -> BrowserType {
  BrowserType::firefox()
}

/// Playwright top-level `webkit` accessor. macOS-only; constructing the
/// type on other platforms is allowed but `launch()` returns a typed
/// error.
#[must_use]
#[cfg(feature = "webkit")]
pub fn webkit() -> BrowserType {
  BrowserType::webkit()
}

#[must_use]
#[cfg(feature = "webdriver")]
pub fn safari() -> BrowserType {
  BrowserType::safari()
}

#[must_use]
#[cfg(feature = "webdriver")]
pub fn ladybird() -> BrowserType {
  BrowserType::ladybird()
}

#[must_use]
pub fn lightpanda() -> BrowserType {
  BrowserType::lightpanda()
}

#[must_use]
pub fn blood_browser() -> BrowserType {
  BrowserType::blood_browser()
}
