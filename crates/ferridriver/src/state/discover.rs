//! The program of a browser, Chrome launch flags, and CDP endpoint discovery.

use std::path::{Path, PathBuf};

use ferridriver_product::{Channel, Product, Profile};

use crate::backend::BackendKind;
use crate::error::{FerriError, Result};

/// The program that `backend` drives `product` with: of the `channel` that was asked for, or else
/// of the one that speaks the protocol.
///
/// # Errors
///
/// As [`crate::install::locate`].
pub(crate) fn program(
  product: Product,
  backend: BackendKind,
  channel: Option<&str>,
  headless: bool,
) -> Result<PathBuf> {
  let over = || product.channel_over(backend.protocol()).map(|channel| &*channel.name);
  crate::install::locate(product, channel.or_else(over), headless)
}

pub(super) async fn discover_ws_with_headers(
  http_url: &str,
  headers: Option<&rustc_hash::FxHashMap<String, String>>,
) -> Result<String> {
  let budget = crate::operation_budget::OperationBudget::current(10_000)?;
  budget.wait(async {
    let mut url = reqwest::Url::parse(http_url).map_err(|error| FerriError::invalid_argument("url", error.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
      return Err(FerriError::invalid_argument("url", "CDP discovery requires an HTTP or HTTPS endpoint"));
    }
    url.set_path(&format!("{}/json/version", url.path().trim_end_matches('/')));
    let response = crate::backend::http::http_client(headers)?.get(url.clone()).send().await
      .map_err(|error| FerriError::backend(format!("CDP discovery request failed: {error}")))?;
    if !response.status().is_success() {
      return Err(FerriError::backend(format!(
        "CDP discovery returned HTTP {}. Pass the browser WebSocket URL directly or use the profile's DevToolsActivePort file.", response.status()
      )));
    }
    let peer = response.remote_addr();
    let version: crate::backend::cdp::DevToolsVersion = response.json().await.map_err(|error| FerriError::backend(format!("Parse /json/version: {error}")))?;
    let endpoint = version.web_socket_debugger_url.as_deref().ok_or_else(|| FerriError::backend("No webSocketDebuggerUrl in /json/version"))?;
    let websocket = reqwest::Url::parse(endpoint).map_err(|error| FerriError::backend(format!("Invalid debugger endpoint: {error}")))?;
    // Local Chrome can advertise localhost despite listening on only one IP family.
    if websocket.scheme() == "ws" && websocket.host_str() == Some("localhost")
      && let Some(peer) = peer.filter(|address| address.ip().is_loopback())
      && (url.host_str() == Some("localhost") || url.host_str().is_some_and(|host| host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback()))) {
      return Ok(pin_ws_authority(endpoint, peer));
    }
    Ok(endpoint.to_owned())
  }).await.map_err(|error| error.error("discovering CDP endpoint"))?
}

/// Replace the host:port authority of a `ws://`/`wss://` URL with `addr`,
/// preserving the scheme and path. Returns the URL unchanged if it does not
/// look like a ws URL with an authority.
pub(super) fn pin_ws_authority(ws_url: &str, addr: std::net::SocketAddr) -> String {
  for scheme in ["ws://", "wss://"] {
    if let Some(rest) = ws_url.strip_prefix(scheme) {
      let path = rest.find('/').and_then(|i| rest.get(i..)).unwrap_or("");
      return format!("{scheme}{addr}{path}");
    }
  }
  ws_url.to_string()
}

/// The address of the running browser of `channel`, which is in the `DevToolsActivePort` file of
/// its profile.
pub(super) fn discover_chrome_ws(channel: &str, explicit_user_data_dir: Option<&str>) -> Result<String> {
  let named = with_a_profile(channel);
  let candidates = match (explicit_user_data_dir, named) {
    (Some(dir), _) => vec![PathBuf::from(dir)],
    (None, Some(named)) => named.profiles.iter().filter_map(directory_of).collect(),
    (None, None) => {
      return Err(FerriError::invalid_argument(
        "channel",
        format!("no browser with the channel \"{channel}\" keeps a profile to find it by"),
      ));
    },
  };

  // A profile directory existing proves only that the browser is installed. Only
  // DevToolsActivePort proves one is running with debugging on, so keep walking
  // the candidates until a readable port file turns up.
  let mut last_err = None;
  for user_data_dir in &candidates {
    let port_file = user_data_dir.join("DevToolsActivePort");
    match std::fs::read_to_string(&port_file) {
      Ok(content) => return parse_devtools_active_port(&content),
      Err(e) => last_err = Some(format!("{}: {e}", port_file.display())),
    }
  }

  let browser = named.map_or(channel, |named| &named.title);
  Err(FerriError::Backend(format!(
    "Cannot read DevToolsActivePort ({}). Ensure {browser} is running with remote debugging \
     enabled at chrome://inspect/#remote-debugging, or pass user_data_dir explicitly.",
    last_err.unwrap_or_else(|| "no candidate profile directories".to_string())
  )))
}

/// The channel called `name` of a browser whose own profile tells where it listens.
fn with_a_profile(name: &str) -> Option<&'static Channel> {
  let named = Product::ALL.into_iter().filter_map(|product| product.channel(name));
  named.into_iter().find(|channel| !channel.profiles.is_empty())
}

fn directory_of(profile: &Profile) -> Option<PathBuf> {
  let home = || {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    home.map(PathBuf::from)
  };
  let (root, below): (_, &str) = match std::env::consts::OS {
    "macos" => (home()?.join("Library/Application Support"), &profile.mac),
    "windows" => {
      let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
      let local = local.or_else(|| Some(home()?.join("AppData").join("Local")));
      (local?, &profile.windows)
    },
    _ => (home()?.join(".config"), &profile.linux),
  };
  Some(root.join(Path::new(below)))
}

pub(super) fn parse_devtools_active_port(content: &str) -> Result<String> {
  let lines: Vec<&str> = content.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
  let (Some(port_line), Some(path)) = (lines.first(), lines.get(1)) else {
    return Err(FerriError::Backend(format!(
      "Invalid DevToolsActivePort content: {content:?}"
    )));
  };

  let port: u16 = port_line
    .parse()
    .map_err(|_| FerriError::Backend(format!("Invalid port '{port_line}' in DevToolsActivePort")))?;

  Ok(format!("ws://127.0.0.1:{port}{path}"))
}

/// Common Chrome/Chromium launch flags used by cdp-pipe and cdp-ws backends.
#[must_use]
/// Build Chrome flags matching Playwright's launch sequence exactly.
/// Order: chromiumSwitches → headless flags → sandbox → user args.
pub fn chrome_flags(headless: bool, extra_args: &[String]) -> Vec<String> {
  chrome_flags_with(headless, extra_args, None, false)
}

/// [`chrome_flags`] with Playwright's `ignoreDefaultArgs`.
///
/// Every built-in switch is a policy decision that can conflict with a
/// caller's environment (a proxy that needs background networking, an
/// extension that needs the sandbox). Playwright has always let a
/// caller drop them; ferridriver carried the option on `LaunchPlan` and
/// then applied it nowhere, so the flags were unconditional.
#[must_use]
pub fn chrome_flags_with(
  headless: bool,
  extra_args: &[String],
  ignore: Option<&crate::options::IgnoreDefaultArgs>,
  sandbox: bool,
) -> Vec<String> {
  use crate::options::IgnoreDefaultArgs;

  let drop_all = matches!(ignore, Some(IgnoreDefaultArgs::All));
  let dropped: &[String] = match ignore {
    Some(IgnoreDefaultArgs::Some(list)) => list,
    _ => &[],
  };
  // Compare on the switch NAME so `--foo=bar` is dropped by `--foo`.
  let is_dropped = |flag: &str| {
    let name = flag.split('=').next().unwrap_or(flag);
    dropped.iter().any(|d| {
      let d_name = d.split('=').next().unwrap_or(d);
      d_name == name
    })
  };

  let mut flags: Vec<String> = Vec::with_capacity(40 + extra_args.len());
  let loads_extension = extra_args.iter().any(|arg| arg.starts_with("--load-extension="));

  // 1. Base chromiumSwitches (from Playwright's chromiumSwitches.ts)
  if !drop_all {
    for f in CHROMIUM_SWITCHES {
      if loads_extension && *f == "--disable-extensions" {
        continue;
      }
      if !is_dropped(f) {
        flags.push((*f).into());
      }
    }
  }

  // 2. Always added after base switches
  if !drop_all && !is_dropped("--enable-unsafe-swiftshader") {
    flags.push("--enable-unsafe-swiftshader".into());
  }

  // 3. Headless flags (Playwright adds these when headless=true).
  // Playwright passes bare `--headless` too — Chrome maps to
  // `--headless=old` on full chrome. The 2x perf gap on Regular
  // Chrome lives elsewhere, not in this flag (verified via
  // playwright-core/lib/server/chromium/chromium.js:288).
  //
  // Filtered by `ignoreDefaultArgs` like every other section: Playwright
  // builds the headless switches inside `defaultArgs()`, so
  // `ignoreDefaultArgs: true` drops them there too. Gating only sections
  // 1/2/4 left the caller with a browser that was still forced headless
  // after asking for no defaults at all.
  if headless && !drop_all {
    for f in ["--headless", "--hide-scrollbars", "--mute-audio"] {
      if !is_dropped(f) {
        flags.push(f.into());
      }
    }
    // No colour scheme is pinned here: a page is emulated light unless
    // asked otherwise, and `colorScheme: null` hands it back to whatever
    // the browser does on this host, as it does in Playwright.
    if !is_dropped("--blink-settings") {
      flags.push(
        "--blink-settings=primaryHoverType=2,availableHoverTypes=2,primaryPointerType=4,availablePointerTypes=4".into(),
      );
    }
  }

  // 4. Sandbox control (Playwright disables by default unless chromiumSandbox=true)
  if !sandbox && !drop_all && !is_dropped("--no-sandbox") {
    flags.push("--no-sandbox".into());
  }

  // 5. User-provided args. Never filtered: `ignoreDefaultArgs` names
  // DEFAULTS to drop, so an explicitly-passed arg still wins.
  for arg in extra_args {
    flags.push(arg.clone());
  }

  merge_feature_switches(&mut flags);
  flags
}

/// Chromium reads only the last `--enable-features` and the last
/// `--disable-features`, so a caller's own switch would silently drop the
/// defaults (Playwright appends them the same way and loses them too). Each
/// kind becomes one switch where it first appeared, and a feature named
/// again later moves to that later list, so the caller wins feature by
/// feature over the defaults before it.
///
/// `WebMCP` also brings what an automation client needs from it on builds
/// that gate those separately: `WebMCPTesting` for `getTools()` and
/// `DevToolsWebMCPSupport` for the `DevTools` domain. Chrome 153 enables both
/// with `WebMCP` already; a caller who disables one keeps it disabled.
pub(crate) fn merge_feature_switches(flags: &mut Vec<String>) {
  const ENABLE: &str = "--enable-features=";
  const DISABLE: &str = "--disable-features=";
  // A feature may carry a field trial or parameters: `Name<Trial:key/value`.
  fn name(feature: &str) -> &str {
    let feature = feature.trim_start_matches('*');
    feature.split(['<', ':']).next().unwrap_or(feature)
  }
  let mut lists: [Vec<String>; 2] = [Vec::new(), Vec::new()];
  let mut slots: [Option<usize>; 2] = [None, None];
  let mut kept = Vec::with_capacity(flags.len());
  for flag in flags.drain(..) {
    let (kind, value) = if let Some(value) = flag.strip_prefix(ENABLE) {
      (0, value)
    } else if let Some(value) = flag.strip_prefix(DISABLE) {
      (1, value)
    } else {
      kept.push(flag);
      continue;
    };
    slots[kind].get_or_insert(kept.len());
    for feature in value.split(',').filter(|feature| !feature.is_empty()) {
      for list in &mut lists {
        list.retain(|named| name(named) != name(feature));
      }
      lists[kind].push(feature.to_owned());
    }
  }
  let [enabled, disabled] = &mut lists;
  if enabled.iter().any(|feature| name(feature) == "WebMCP") {
    for companion in ["WebMCPTesting", "DevToolsWebMCPSupport"] {
      if !enabled
        .iter()
        .chain(disabled.iter())
        .any(|feature| name(feature) == companion)
      {
        enabled.push(companion.to_owned());
      }
    }
  }
  let mut switches = Vec::new();
  for (slot, switch, list) in [(slots[0], ENABLE, enabled), (slots[1], DISABLE, disabled)] {
    if let Some(slot) = slot
      && !list.is_empty()
    {
      switches.push((slot, format!("{switch}{}", list.join(","))));
    }
  }
  // Later slots first, so inserting one does not shift the other.
  switches.sort_by_key(|(slot, _)| std::cmp::Reverse(*slot));
  for (slot, switch) in switches {
    kept.insert(slot, switch);
  }
  *flags = kept;
}

/// Chrome switches matching Playwright's `chromiumSwitches()` exactly.
/// See: playwright/packages/playwright-core/src/server/chromium/chromiumSwitches.ts
pub(crate) const CHROMIUM_SWITCHES: &[&str] = &[
  "--disable-field-trial-config",
  "--disable-background-networking",
  "--disable-background-timer-throttling",
  "--disable-backgrounding-occluded-windows",
  "--disable-back-forward-cache",
  "--disable-breakpad",
  "--disable-client-side-phishing-detection",
  "--disable-component-extensions-with-background-pages",
  "--disable-component-update",
  "--no-default-browser-check",
  "--disable-default-apps",
  "--disable-dev-shm-usage",
  "--disable-edgeupdater",
  "--disable-extensions",
  "--disable-features=AvoidUnnecessaryBeforeUnloadCheckSync,BlockInsecurePrivateNetworkRequests,BoundaryEventDispatchTracksNodeRemoval,DestroyProfileOnBrowserClose,DialMediaRouteProvider,GlobalMediaControls,HttpsUpgrades,LensOverlay,MediaRouter,PaintHolding,PrivateNetworkAccessSendPreflights,ThirdPartyStoragePartitioning,Translate,AutoDeElevate,RenderDocument,OptimizationHints,msForceBrowserSignIn,msEdgeUpdateLaunchServicesPreferredVersion",
  "--enable-features=CDPScreenshotNewSurface",
  "--allow-pre-commit-input",
  "--disable-hang-monitor",
  "--disable-ipc-flooding-protection",
  "--disable-popup-blocking",
  "--disable-prompt-on-repost",
  "--disable-renderer-backgrounding",
  "--force-color-profile=srgb",
  "--metrics-recording-only",
  "--no-first-run",
  "--password-store=basic",
  "--use-mock-keychain",
  "--no-service-autorun",
  "--export-tagged-pdf",
  "--disable-search-engine-choice-screen",
  "--unsafely-disable-devtools-self-xss-warnings",
  "--edge-skip-compat-layer-relaunch",
  "--enable-automation",
  "--disable-infobars",
  "--disable-sync",
];
