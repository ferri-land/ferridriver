use std::fmt;
use std::str::FromStr;

macro_rules! features {
  ($($variant:ident $name:literal $level:tt $what:literal;)*) => {
    /// What a caller can ask of a browser.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
    #[repr(u8)]
    pub enum Feature {
      $(#[doc = $what] $variant,)*
    }

    impl Feature {
      /// Every feature, in the order of the levels.
      pub const ALL: &'static [Self] = &[$(Self::$variant),*];

      /// The public name: `input.touch`.
      #[must_use]
      pub const fn name(self) -> &'static str {
        match self { $(Self::$variant => $name,)* }
      }

      /// How much of the API a browser has to offer before this is asked of it,
      /// from 1 (it reads pages) to 5. `None` for what no level needs.
      #[must_use]
      pub const fn level(self) -> Option<u8> {
        match self { $(Self::$variant => features!(@level $level),)* }
      }

      /// What it is, in a sentence.
      #[must_use]
      pub const fn what(self) -> &'static str {
        match self { $(Self::$variant => $what,)* }
      }
    }
  };
  (@level -) => { None };
  (@level $level:literal) => { Some($level) };
}

features! {
  Navigation "navigation" 1 "Go to an address and get its response.";
  History "history" 1 "Go back, go forward and reload.";
  Evaluate "evaluate" 1 "Run a script in a page.";
  Frames "frames" 1 "Reach into the frames of a page.";
  Content "content" 1 "Read the markup and the text of a page.";
  Locators "locators" 1 "Find elements with a selector.";
  Accessibility "accessibility" 1 "Read the accessibility tree.";

  Mouse "input.mouse" 2 "Click, hover and drag with the mouse.";
  Wheel "input.wheel" 2 "Turn the mouse wheel.";
  SecondaryButton "input.secondaryButton" 2 "Press the right or the middle button of the mouse.";
  Keyboard "input.keyboard" 2 "Type and press keys.";
  Files "input.files" 2 "Put files into a file input.";
  FileChooser "fileChooser" 2 "Hear of a file chooser and answer it.";
  Dialogs "dialogs" 2 "Hear of alert, confirm and prompt and answer them.";
  Popups "popups" 2 "Hear of a page that a page opened.";
  Contexts "contexts" 2 "Keep more than one context, each with its own cookies and storage.";
  InitScripts "initScripts" 2 "Run a script before those of the page.";
  Bindings "bindings" 2 "Let a page call a function of the caller.";
  Console "console" 2 "Hear what a page writes to its console.";
  Workers "workers" 2 "Hear of the workers of a page.";
  WorkersEvaluate "workers.evaluate" 2 "Run a script in a worker.";

  NetworkEvents "network.events" 3 "Hear of requests and responses.";
  NetworkBodies "network.bodies" 3 "Read the body of a response.";
  WebSockets "network.webSockets" 3 "Hear of the web sockets of a page and of their messages.";
  Route "route" 3 "Answer, change or abort a request.";
  Headers "headers" 3 "Send more headers with every request.";
  Offline "offline" 3 "Cut a context off from the network.";
  HttpCredentials "httpCredentials" 3 "Log in where a server asks for a password.";
  ContextProxy "proxy.context" 3 "Give a context a proxy of its own.";
  Cookies "cookies" 3 "Read, set and clear cookies.";
  CookiesAnyDomain "cookies.anyDomain" 3 "Do so for other sites than the one a page is on.";
  Storage "storage" 3 "Read and restore what a site keeps in the browser.";
  Downloads "downloads" 3 "Hear of a download and get the file.";
  Permissions "permissions" 3 "Grant and take back permissions.";
  Geolocation "geolocation" 3 "Say where the browser is.";
  UserAgent "userAgent" 3 "Call the browser by another name.";
  Locale "locale" 3 "Give a context another language.";
  Timezone "timezone" 3 "Give a context another time zone.";
  JavaScriptEnabled "javaScriptEnabled" 3 "Turn off the scripts of a page.";
  BypassCsp "bypassCSP" 3 "Set the content security policy of a page aside.";
  BlockServiceWorkers "serviceWorkers.block" 3 "Keep a page from registering a service worker.";
  Referer "navigation.referer" 3 "Say where a navigation came from.";
  BeforeUnload "close.beforeUnload" 3 "Let a page ask before it is closed.";

  Screenshot "screenshot" 4 "Take a picture of a page or an element.";
  FullPage "screenshot.fullPage" 4 "Take a picture of more than what is in view.";
  Viewport "viewport" 4 "Give a page another size.";
  Device "viewport.device" 4 "Give a page another pixel density or a touch screen.";
  Mobile "viewport.mobile" 4 "Lay a page out as a phone does.";
  Screen "viewport.screen" 4 "Give a page a screen of another size than its own.";
  ColorScheme "media.colorScheme" 4 "Show a page in a light or a dark scheme.";
  ReducedMotion "media.reducedMotion" 4 "Ask a page to move less.";
  ForcedColors "media.forcedColors" 4 "Show a page in a palette of the system.";
  Contrast "media.contrast" 4 "Ask a page for more contrast.";
  PrintMedia "media.print" 4 "Show a page as it would be printed.";
  Screencast "screencast" 4 "Record a page.";
  Touch "input.touch" 4 "Tap with a finger.";

  OmitBackground "screenshot.omitBackground" 5 "Take a picture without the white behind a page.";
  Pdf "pdf" 5 "Print a page to PDF.";
  PdfPages "pdf.pages" 5 "Break what is printed into pages, and choose among them.";
  Tracing "tracing" 5 "Record the browser's own performance trace.";
  Coverage "coverage" 5 "Tell which scripts and styles were used.";
  CdpSession "session.cdp" 5 "Send commands of the protocol that Chromium speaks.";
  Extensions "launch.extensions" 5 "Start with extensions.";
  CancelDownload "downloads.cancel" 5 "Stop a download.";

  CpuProfile "cpuProfile" - "Profile the scripts of a page.";
  HeapSnapshot "heapSnapshot" - "Take a V8 heap snapshot.";
  Metrics "metrics" - "Read the browser's performance counters.";
  Gc "gc" - "Collect the garbage of a page.";
  CpuThrottling "throttle.cpu" - "Slow a page down.";
  NetworkThrottling "throttle.network" - "Slow the network of a page down.";
  ServiceWorkers "serviceWorkers" - "Hear of service workers and run scripts in them.";
  WebMcp "webMcp" - "Call the tools that a page offers.";
  WebKitSession "session.webkit" - "Send commands of the protocol of the browser's own inspector.";
  Window "window" - "Resize and maximize the window a page is in.";
  Annotate "annotate" - "Let a person mark up a page.";
  HoldHover "input.hold" - "Keep an element hovered while the pointer is elsewhere.";
  HoldViewport "viewport.hold" - "Show a page at another size for a while and go back to its window's.";
  LiveContext "contextOptions.live" - "Change what a context was made with while its pages are open.";
  ClientCertificates "clientCertificates" - "Present a client certificate.";
  Crashes "crashes" - "Hear that a page crashed.";
  ReportsUserAgent "version.userAgent" - "Tell the user agent before a page is open.";
  ParallelSessions "parallelSessions" - "Run more than one session at a time.";
  LaunchArgs "launch.args" - "Start with arguments of the caller.";
  IgnoreDefaultArgs "launch.ignoreDefaultArgs" - "Start without some of ferridriver's own arguments.";
  Profile "launch.profile" - "Start with a profile directory.";
  LaunchProxy "launch.proxy" - "Start with a proxy.";
  Headless "launch.headless" - "Start without a window.";
  Headed "launch.headed" - "Start with a window.";
  CaCerts "launch.caCerts" - "Trust one more certificate authority.";
  LaunchServer "launch.server" - "Be launched as a server that others connect to.";
}

impl fmt::Display for Feature {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(self.name())
  }
}

/// A name that is no feature's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownFeature {
  pub name: String,
  /// The feature whose name is closest to it.
  pub nearest: Feature,
}

impl fmt::Display for UnknownFeature {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(
      f,
      "unknown feature {:?}; did you mean {:?}?",
      self.name,
      self.nearest.name()
    )
  }
}

impl std::error::Error for UnknownFeature {}

impl FromStr for Feature {
  type Err = UnknownFeature;

  fn from_str(name: &str) -> Result<Self, Self::Err> {
    Self::try_from(name.to_owned())
  }
}

impl TryFrom<String> for Feature {
  type Error = UnknownFeature;

  fn try_from(name: String) -> Result<Self, Self::Error> {
    if let Some(named) = Self::ALL.iter().find(|feature| feature.name() == name) {
      return Ok(*named);
    }
    let nearest = Self::ALL.iter().min_by_key(|feature| distance(&name, feature.name()));
    Err(UnknownFeature {
      nearest: nearest.copied().unwrap_or(Self::Navigation),
      name,
    })
  }
}

/// How many letters have to be added, left out or changed to get from one name to the other.
fn distance(from: &str, to: &str) -> usize {
  let to: Vec<char> = to.chars().flat_map(char::to_lowercase).collect();
  let mut row: Vec<usize> = (0..=to.len()).collect();
  for (line, letter) in from.chars().flat_map(char::to_lowercase).enumerate() {
    let mut corner = std::mem::replace(&mut row[0], line + 1);
    for (at, other) in to.iter().enumerate() {
      let changed = corner + usize::from(letter != *other);
      corner = row[at + 1];
      row[at + 1] = changed.min(corner + 1).min(row[at] + 1);
    }
  }
  row.last().copied().unwrap_or_default()
}

impl serde::Serialize for Feature {
  fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(self.name())
  }
}

impl<'de> serde::Deserialize<'de> for Feature {
  fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    let name = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
    name.parse().map_err(serde::de::Error::custom)
  }
}

/// A set of features.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Features(u128);

impl Features {
  pub const ALL: Self = Self(u128::MAX >> (u128::BITS as usize - Feature::ALL.len()));
  pub const NONE: Self = Self(0);
  /// The highest level.
  pub const LEVELS: u8 = 5;

  const fn bit(feature: Feature) -> u128 {
    1 << feature as u8
  }

  #[must_use]
  pub const fn of(features: &[Feature]) -> Self {
    let (mut set, mut at) = (Self::NONE, 0);
    while at < features.len() {
      set.0 |= Self::bit(features[at]);
      at += 1;
    }
    set
  }

  #[must_use]
  pub const fn has(self, feature: Feature) -> bool {
    self.0 & Self::bit(feature) != 0
  }

  #[must_use]
  pub const fn without(self, feature: Feature) -> Self {
    Self(self.0 & !Self::bit(feature))
  }

  /// How much of the API a browser with these offers, from 0 to [`Self::LEVELS`]: the highest
  /// level where nothing is missing, there or below.
  #[must_use]
  pub fn level(self) -> u8 {
    let missing = Feature::ALL.iter().filter(|feature| !self.has(**feature));
    let lowest = missing.filter_map(|feature| feature.level()).min();
    lowest.map_or(Self::LEVELS, |level| level - 1)
  }

  pub fn iter(self) -> impl Iterator<Item = Feature> {
    Feature::ALL.iter().copied().filter(move |feature| self.has(*feature))
  }
}

impl fmt::Debug for Features {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_set().entries(self.iter().map(Feature::name)).finish()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_name_reads_back_as_its_feature_and_a_wrong_one_names_the_nearest() {
    for feature in Feature::ALL {
      assert_eq!(feature.name().parse(), Ok(*feature));
    }
    let unknown = "timezon".parse::<Feature>().unwrap_err();
    assert_eq!(unknown.nearest, Feature::Timezone);
  }

  #[test]
  fn a_set_tells_its_members_and_its_level() {
    let set = Features::ALL.without(Feature::Pdf);
    assert!(!set.has(Feature::Pdf) && set.has(Feature::Tracing));
    assert_eq!(set.iter().count(), Feature::ALL.len() - 1);
    assert_eq!(set.level(), 4);
    assert_eq!(Features::ALL.without(Feature::Window).level(), Features::LEVELS);
    assert_eq!(Features::NONE.level(), 0);
  }

  #[test]
  fn the_typescript_declarations_name_every_feature() {
    let path = concat!(
      env!("CARGO_MANIFEST_DIR"),
      "/../ferridriver-types/packages/test/index.d.ts"
    );
    let declared = std::fs::read_to_string(path).expect("the declarations");
    let (_, union) = declared.split_once("export type BrowserFeature =").expect("the type");
    let (union, _) = union.split_once(';').expect("its end");
    let names: Vec<&str> = union.split('\'').skip(1).step_by(2).collect();
    let features: Vec<&str> = Feature::ALL.iter().map(|feature| feature.name()).collect();
    assert_eq!(names, features);
  }
}
