//! What the browser at the other end of a connection is, and what it can do.

use std::borrow::Cow;
use std::sync::Arc;

use ferridriver_product::{Deviation, Deviations, Feature, Features, Lack, Refused, Support};

use super::Protocol;
#[cfg(feature = "webdriver")]
use super::WebDriverProtocol;
use super::refusal::Refusal;
use crate::Product;
use crate::error::{FerriError, Result};
use crate::options::{
  BrowserContextOptions, EmulateMediaOptions, LaunchPlan, MediaOverride, ServiceWorkerPolicy, ViewportConfig,
  ViewportOption,
};
use crate::state::ConnectMode;

/// A browser that is being driven. It is settled when the browser has answered its first
/// message and never changes, so every page of it can be asked without asking the browser.
#[derive(Debug)]
pub struct Session {
  browser: Product,
  /// What a sentence calls it.
  title: Cow<'static, str>,
  protocol: Protocol,
  features: Features,
  deviations: Deviations,
  /// What this one lacks beside its protocol and its kind, as the start told.
  met: Box<[Lack]>,
}

impl Session {
  pub(crate) fn new(browser: Product, protocol: Protocol, met: impl IntoIterator<Item = Lack>) -> Arc<Self> {
    let deviations = browser.deviations(protocol);
    Self::titled(Cow::Borrowed(browser.title()), browser, protocol, met, deviations)
  }

  /// Some browser, for a test that needs one.
  #[cfg(test)]
  pub(crate) fn plain() -> Arc<Self> {
    Self::new(Product::DEFAULT, Protocol::Cdp, [])
  }

  /// What the browser that `plan` and `connection` lead to is known to be before it is there. The
  /// session of the running one may lack more, which [`crate::Browser::support`] knows. `None`
  /// where the server at the other end has yet to choose the protocol.
  #[must_use]
  pub fn foreseen(plan: &LaunchPlan, connection: &ConnectMode) -> Option<Arc<Self>> {
    use ferridriver_product::lacks;
    let of_plan = |met: &[Lack]| Self::new(plan.kind, plan.backend.protocol(), met.iter().cloned());
    Some(match connection {
      ConnectMode::Launch if plan.headless => of_plan(&[lacks::WITHOUT_WINDOW]),
      ConnectMode::Launch | ConnectMode::ConnectUrl(_) | ConnectMode::ConnectUrlWith { .. } => of_plan(&[]),
      ConnectMode::AutoConnect { .. } => Self::new(Product::DEFAULT, Protocol::Cdp, []),
      ConnectMode::Device { target, .. } => Self::new(
        target.browser(),
        target.backend().protocol(),
        target.lacks().iter().cloned(),
      ),
      #[cfg(feature = "webdriver")]
      ConnectMode::WebDriver {
        browser_name, protocol, ..
      } => match protocol {
        WebDriverProtocol::Auto => return None,
        WebDriverProtocol::Classic => Self::named(browser_name, Protocol::WebDriver, [], Deviations::NONE),
        WebDriverProtocol::Bidi => Self::named(browser_name, Protocol::Bidi, [], Deviations::NONE),
      },
      #[cfg(not(feature = "webdriver"))]
      ConnectMode::WebDriver { .. } => return None,
    })
  }

  /// The browser that calls itself `name` in the capabilities of its session. The start told what
  /// it lacks and how it deviates beside what is known of it.
  #[cfg(feature = "webdriver")]
  pub(crate) fn named(
    name: &str,
    protocol: Protocol,
    met: impl IntoIterator<Item = Lack>,
    deviations: Deviations,
  ) -> Arc<Self> {
    // What one lacks that nobody here knows is only what its protocol does.
    let (title, browser) = match Product::called(name) {
      Some(browser) => (Cow::Borrowed(browser.title()), browser),
      None => (Cow::Owned(name.to_owned()), Product::DEFAULT),
    };
    let deviations = browser.deviations(protocol).and(deviations);
    Self::titled(title, browser, protocol, met, deviations)
  }

  fn titled(
    title: Cow<'static, str>,
    browser: Product,
    protocol: Protocol,
    met: impl IntoIterator<Item = Lack>,
    deviations: Deviations,
  ) -> Arc<Self> {
    let met: Box<[Lack]> = met.into_iter().collect();
    let features = met.iter().fold(browser.features(protocol), |features, lack| {
      features.without(lack.feature)
    });
    Arc::new(Self {
      browser,
      title,
      protocol,
      features,
      deviations,
      met,
    })
  }

  #[must_use]
  pub fn browser(&self) -> Product {
    self.browser
  }

  #[must_use]
  pub fn protocol(&self) -> Protocol {
    self.protocol
  }

  /// Everything it can do.
  #[must_use]
  pub fn features(&self) -> Features {
    self.features
  }

  /// Whether its backend has to make up for this.
  pub(crate) fn deviates(&self, deviation: Deviation) -> bool {
    self.deviations.has(deviation)
  }

  /// What it cannot do, in the order of [`Feature::ALL`].
  pub fn lacks(&self) -> impl Iterator<Item = &Lack> {
    Feature::ALL.iter().filter_map(|feature| self.lack(*feature))
  }

  fn lack(&self, feature: Feature) -> Option<&Lack> {
    if self.features.has(feature) {
      return None;
    }
    let is_it = |lack: &&Lack| lack.feature == feature;
    let met = self.met.iter().find(is_it);
    met.or_else(|| self.browser.lacks_over(self.protocol).find(is_it))
  }

  /// Whether it can do this, and why not.
  #[must_use]
  pub fn support(&self, feature: Feature) -> Support {
    Support::of(self.lack(feature), self.browser.is_measured(self.protocol))
  }

  /// Refuse a call that needs `feature` where the browser does not have it.
  ///
  /// # Errors
  ///
  /// [`FerriError::Unsupported`], with why and what to do instead.
  pub fn require(&self, feature: Feature) -> Result<()> {
    if self.features.has(feature) {
      Ok(())
    } else {
      Err(self.refused(feature))
    }
  }

  /// Refuse the options of a context that the browser cannot apply, before any is.
  pub(crate) fn require_options(&self, options: &BrowserContextOptions) -> Result<()> {
    for feature in wanted(options) {
      self.require(feature)?;
    }
    self.media(options.emulated_media()).map(|_| ())
  }

  /// [`Self::require_options`] for the size and the kind of a screen.
  pub(crate) fn require_viewport(&self, viewport: &ViewportConfig) -> Result<()> {
    self.require(Feature::Viewport)?;
    if is_device(viewport.device_scale_factor, viewport.has_touch) {
      self.require(Feature::Device)?;
    }
    if viewport.is_mobile {
      self.require(Feature::Mobile)?;
    }
    Ok(())
  }

  /// `media` without what it asks of a browser that is that way already. What the browser cannot
  /// be told otherwise is refused.
  pub(crate) fn media(&self, mut media: EmulateMediaOptions) -> Result<EmulateMediaOptions> {
    for (feature, field) in [
      (Feature::PrintMedia, &mut media.media),
      (Feature::ColorScheme, &mut media.color_scheme),
      (Feature::ReducedMotion, &mut media.reduced_motion),
      (Feature::ForcedColors, &mut media.forced_colors),
      (Feature::Contrast, &mut media.contrast),
    ] {
      if let Some(lack) = self.lack(feature)
        && let MediaOverride::Set(value) = field
      {
        if lack.always.as_deref() != Some(value.as_str()) {
          return Err(self.refused(feature));
        }
        *field = MediaOverride::Unchanged;
      }
    }
    Ok(media)
  }

  #[cold]
  pub(crate) fn refused(&self, feature: Feature) -> FerriError {
    FerriError::refused(Refused::of(self.title.clone(), feature, self.lack(feature)))
  }

  /// A refusal of `feature` that only holds for what was asked of it this time.
  #[cold]
  pub(crate) fn refused_this(
    &self,
    feature: Feature,
    why: impl Into<Cow<'static, str>>,
    instead: Option<&'static str>,
  ) -> FerriError {
    FerriError::refused(Refused {
      browser: self.title.clone(),
      feature,
      why: why.into(),
      instead: instead.map(Cow::Borrowed),
    })
  }

  /// What came of giving a page the options of its context, each by its name. A refusal stays one.
  pub(crate) fn applied(&self, options: impl IntoIterator<Item = (&'static str, Result<()>)>) -> Result<()> {
    let mut failed = Vec::new();
    for (option, outcome) in options {
      let outcome = match feature_of(option) {
        Some(feature) => self.answered(feature, outcome),
        None => outcome,
      };
      match outcome {
        Ok(()) => {},
        Err(refused @ FerriError::Unsupported(_)) => return Err(refused),
        Err(error) => failed.push(format!("{option}: {error}")),
      }
    }
    if failed.is_empty() {
      Ok(())
    } else {
      Err(FerriError::Backend(failed.join("; ")))
    }
  }

  /// Say of a command that the browser turned out not to know which feature it was for.
  pub(crate) fn answered<T>(&self, feature: Feature, answer: Result<T>) -> Result<T> {
    answer.map_err(|error| match Refusal::of(&error) {
      Some(Refusal::Unknown) => self.disowned(feature, &error),
      _ => error,
    })
  }

  #[cold]
  fn disowned(&self, feature: Feature, error: &FerriError) -> FerriError {
    self.refused_this(feature, format!("it does not know the command ({error})"), None)
  }
}

/// What a browser has to have for an event to come.
pub(crate) fn told_by(event: &str) -> Option<Feature> {
  match event {
    "console" => Some(Feature::Console),
    "crash" => Some(Feature::Crashes),
    "download" => Some(Feature::Downloads),
    "filechooser" => Some(Feature::FileChooser),
    "popup" => Some(Feature::Popups),
    "request" | "requestfailed" | "requestfinished" | "response" => Some(Feature::NetworkEvents),
    "serviceworker" => Some(Feature::ServiceWorkers),
    "websocket" => Some(Feature::WebSockets),
    "worker" => Some(Feature::Workers),
    _ => None,
  }
}

/// What an option of a context asks for.
fn feature_of(option: &str) -> Option<Feature> {
  match option {
    "timezoneId" => Some(Feature::Timezone),
    "extraHTTPHeaders" => Some(Feature::Headers),
    "screen" => Some(Feature::Screen),
    "hasTouch" => Some(Feature::Device),
    "networkConditions" => Some(Feature::Offline),
    "cpuThrottling" => Some(Feature::CpuThrottling),
    "serviceWorkers" => Some(Feature::BlockServiceWorkers),
    "acceptDownloads" => Some(Feature::Downloads),
    named => named.parse().ok(),
  }
}

/// What the options of a context need, but for the media, which a browser may be stuck at.
fn wanted(options: &BrowserContextOptions) -> impl Iterator<Item = Feature> {
  let listed = |list: Option<&[String]>| list.is_some_and(|list| !list.is_empty());
  let is_sized = matches!(options.viewport, ViewportOption::Size { .. });
  [
    (is_sized, Feature::Viewport),
    (options.viewport.is_maximized(), Feature::Window),
    (
      is_device(
        options.device_scale_factor.unwrap_or(1.0),
        options.has_touch == Some(true),
      ),
      Feature::Device,
    ),
    (options.is_mobile == Some(true), Feature::Mobile),
    (options.screen.is_some(), Feature::Screen),
    (options.user_agent.is_some(), Feature::UserAgent),
    (options.locale.is_some(), Feature::Locale),
    (options.timezone_id.is_some(), Feature::Timezone),
    (options.geolocation.is_some(), Feature::Geolocation),
    (
      listed(options.permissions.as_deref()) || !options.origin_permissions.is_empty(),
      Feature::Permissions,
    ),
    (options.java_script_enabled == Some(false), Feature::JavaScriptEnabled),
    (options.bypass_csp == Some(true), Feature::BypassCsp),
    (options.offline == Some(true), Feature::Offline),
    (
      options
        .extra_http_headers
        .as_ref()
        .is_some_and(|extra| !extra.is_empty()),
      Feature::Headers,
    ),
    (
      options.http_credentials.as_ref().is_some_and(|all| !all.is_empty()),
      Feature::HttpCredentials,
    ),
    (options.proxy.is_some(), Feature::ContextProxy),
    (
      options.service_workers == Some(ServiceWorkerPolicy::Block),
      Feature::BlockServiceWorkers,
    ),
    (
      options.client_certificates.as_ref().is_some_and(|all| !all.is_empty()),
      Feature::ClientCertificates,
    ),
    (options.record_video.is_some(), Feature::Screencast),
    (options.record_har.is_some(), Feature::NetworkEvents),
    (
      options
        .network_conditions
        .is_some_and(|conditions| conditions.is_throttled()),
      Feature::NetworkThrottling,
    ),
    (
      options.cpu_throttling_rate.is_some_and(|rate| rate > 1.0),
      Feature::CpuThrottling,
    ),
  ]
  .into_iter()
  .filter_map(|(is_wanted, feature)| is_wanted.then_some(feature))
}

/// Whether this is more than a window of some size on a desk.
fn is_device(scale: f64, has_touch: bool) -> bool {
  has_touch || (scale - 1.0).abs() > f64::EPSILON
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::backend::any_page::OFFERED;
  use crate::options::LaunchOptions;
  use crate::products;

  #[test]
  fn what_a_browser_lacks_is_known_before_it_starts() {
    let of = |kind, options| LaunchPlan::from_public(kind, None, options).unwrap();
    let headed = LaunchOptions {
      headless: Some(false),
      ..LaunchOptions::default()
    };
    let has = |plan: &LaunchPlan, feature| {
      let session = Session::foreseen(plan, &ConnectMode::Launch).unwrap();
      session.features().has(feature)
    };
    let headless = of(products::CHROMIUM, LaunchOptions::default());
    assert!(has(&headless, Feature::Pdf) && !has(&headless, Feature::Window));
    assert!(has(&of(products::CHROMIUM, headed), Feature::Window));
    let juggler = of(products::FIREFOX, LaunchOptions::default());
    assert!(has(&juggler, Feature::WebSockets) && !has(&juggler, Feature::Pdf));
    let stock = LaunchOptions {
      channel: Some("moz-firefox".to_owned()),
      ..LaunchOptions::default()
    };
    let stock = of(products::FIREFOX, stock);
    assert!(has(&stock, Feature::Pdf) && !has(&stock, Feature::WebSockets));
  }

  /// Each browser over each protocol that ferridriver drives it with.
  const DRIVEN: [(Product, Protocol); 11] = [
    (products::CHROMIUM, Protocol::Cdp),
    (products::CHROMIUM, Protocol::Bidi),
    (products::CHROMIUM, Protocol::WebDriver),
    (products::FIREFOX, Protocol::Juggler),
    (products::FIREFOX, Protocol::Bidi),
    (products::FIREFOX, Protocol::WebDriver),
    (products::WEBKIT, Protocol::WebKit),
    (products::SAFARI, Protocol::WebDriver),
    (products::LADYBIRD, Protocol::Bidi),
    (products::LIGHTPANDA, Protocol::Cdp),
    (products::BLOOD_BROWSER, Protocol::Cdp),
  ];

  fn lacks_of(protocol: Protocol, feature: Feature) -> bool {
    let mut lacks = protocol.lacks().iter().copied().flatten();
    lacks.any(|lack| lack.feature == feature)
  }

  #[test]
  fn a_protocol_lacks_what_its_backend_has_no_code_for() {
    for protocol in Protocol::ALL {
      for &feature in Feature::ALL {
        let mut calls = OFFERED.iter().filter(|(offered, _)| *offered == feature).peekable();
        if calls.peek().is_some() {
          let is_offered = calls.all(|(_, by)| by.contains(&protocol));
          assert_eq!(is_offered, !lacks_of(protocol, feature), "{feature} over {protocol:?}");
        }
      }
    }
  }

  #[test]
  fn every_lack_is_refused_with_its_reason_and_everything_else_is_not() {
    for (browser, protocol) in DRIVEN {
      let session = Session::new(browser, protocol, []);
      for &feature in Feature::ALL {
        let who = format!("{feature} in {browser:?} over {protocol:?}");
        match session.support(feature) {
          Support::No { why, instead } => {
            assert!(!session.features().has(feature), "{who}");
            let error = session.require(feature).unwrap_err();
            let refused = error.refusal().expect("a refusal");
            assert_eq!(
              (refused.feature, &refused.why, &refused.instead),
              (feature, &why, &instead),
              "{who}"
            );
            assert_eq!(refused.browser, browser.title(), "{who}");
            assert!(!why.is_empty() && !why.ends_with('.'), "{who}: {why}");
          },
          Support::Yes | Support::Unverified => {
            assert!(session.require(feature).is_ok(), "{who}");
            assert_eq!(session.lacks().find(|lack| lack.feature == feature), None, "{who}");
          },
        }
        assert_eq!(browser.support(protocol, feature), session.support(feature), "{who}");
      }
    }
  }

  #[test]
  fn what_the_start_told_comes_before_what_is_known() {
    let phone = ferridriver_product::lacks::CHROME_ON_A_DEVICE.iter().cloned();
    let session = Session::new(products::CHROMIUM, Protocol::Cdp, phone);
    assert_eq!(
      session.require(Feature::Contexts).unwrap_err().to_string(),
      "Chromium has no contexts: Chrome on Android has one context. Instead: use the default context"
    );
    assert!(session.require(Feature::Pdf).is_ok());
  }

  #[test]
  fn a_context_is_refused_for_the_first_option_the_browser_lacks() {
    let session = Session::new(products::LIGHTPANDA, Protocol::Cdp, []);
    let options = BrowserContextOptions {
      locale: Some("fr-FR".into()),
      timezone_id: Some("Asia/Tokyo".into()),
      ..Default::default()
    };
    let error = session.require_options(&options).unwrap_err();
    assert_eq!(error.refusal().map(|refused| refused.feature), Some(Feature::Timezone));
    assert!(session.require_options(&BrowserContextOptions::default()).is_ok());
  }

  #[test]
  fn media_a_browser_is_stuck_at_are_no_error() {
    let session = Session::new(products::LIGHTPANDA, Protocol::Cdp, []);
    let asked = |scheme: &str| EmulateMediaOptions {
      color_scheme: MediaOverride::Set(scheme.to_owned()),
      ..Default::default()
    };
    let light = session.media(asked("light")).unwrap();
    assert_eq!(light.color_scheme, MediaOverride::Unchanged);
    let dark = session.media(asked("dark")).unwrap_err();
    assert_eq!(
      dark.refusal().map(|refused| refused.feature),
      Some(Feature::ColorScheme)
    );
  }

  #[test]
  fn a_command_the_browser_disowns_is_refused_as_what_it_was_for() {
    let session = Session::new(products::BLOOD_BROWSER, Protocol::Cdp, []);
    let unknown = FerriError::protocol("Page.printToPDF", "'Page.printToPDF' wasn't found");
    let error = session.answered(Feature::Pdf, Err::<(), _>(unknown)).unwrap_err();
    assert_eq!(error.refusal().map(|refused| refused.feature), Some(Feature::Pdf));
    let failed = FerriError::protocol("Page.printToPDF", "Printing failed");
    let error = session.answered(Feature::Pdf, Err::<(), _>(failed)).unwrap_err();
    assert_eq!(error.refusal(), None);
  }

  #[cfg(feature = "webdriver")]
  #[test]
  fn a_browser_nobody_knows_keeps_its_name() {
    let session = Session::named("Servo", Protocol::WebDriver, [], Deviations::NONE);
    let error = session.require(Feature::Route).unwrap_err();
    assert!(error.to_string().starts_with("Servo has no route: "), "{error}");
  }

  #[test]
  fn levels() {
    let level = |browser: Product, protocol| browser.features(protocol).level();
    assert_eq!(level(products::CHROMIUM, Protocol::Cdp), 5);
    assert_eq!(level(products::FIREFOX, Protocol::Juggler), 4);
    assert_eq!(level(products::LIGHTPANDA, Protocol::Cdp), 1);
    assert_eq!(level(products::SAFARI, Protocol::WebDriver), 1);
  }
}
