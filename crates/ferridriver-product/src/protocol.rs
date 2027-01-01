use std::fmt;
use std::str::FromStr;

use crate::lacks::over;
use crate::{Deviation, Deviations, Lack, Product, products};

/// The protocol that a browser is driven over, whatever carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Protocol {
  /// Chrome `DevTools` Protocol.
  Cdp,
  /// Juggler, which Playwright adds to its Firefox.
  Juggler,
  /// `WebDriver` `BiDi`.
  Bidi,
  /// The inspector protocol of Playwright's `WebKit`.
  #[serde(rename = "webkit")]
  WebKit,
  /// W3C Classic `WebDriver`.
  #[serde(rename = "webdriver", alias = "web-driver")]
  WebDriver,
}

impl Protocol {
  pub const ALL: [Self; 5] = [Self::Cdp, Self::Juggler, Self::Bidi, Self::WebKit, Self::WebDriver];

  #[must_use]
  pub const fn name(self) -> &'static str {
    match self {
      Self::Cdp => "cdp",
      Self::Juggler => "juggler",
      Self::Bidi => "bidi",
      Self::WebKit => "webkit",
      Self::WebDriver => "webdriver",
    }
  }

  /// What no browser can do over it.
  #[must_use]
  pub const fn lacks(self) -> &'static [&'static [Lack]] {
    match self {
      Self::Cdp => over::CDP,
      Self::Juggler => over::JUGGLER,
      Self::Bidi => over::BIDI,
      Self::WebKit => over::WEBKIT,
      Self::WebDriver => over::WEBDRIVER,
    }
  }

  /// How every browser answers over it otherwise than over the others.
  #[must_use]
  pub const fn deviations(self) -> Deviations {
    match self {
      Self::WebDriver => Deviations::of(&[Deviation::OneCommandAtATime]),
      Self::Cdp | Self::Juggler | Self::Bidi | Self::WebKit => Deviations::NONE,
    }
  }

  /// The browser that is meant where nobody names one.
  #[must_use]
  pub const fn usual_product(self) -> Product {
    match self {
      Self::Cdp | Self::WebDriver => products::CHROMIUM,
      Self::Juggler | Self::Bidi => products::FIREFOX,
      Self::WebKit => products::WEBKIT,
    }
  }
}

impl fmt::Display for Protocol {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(self.name())
  }
}

/// No protocol has this name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownProtocol(String);

impl fmt::Display for UnknownProtocol {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let known = Protocol::ALL.map(Protocol::name).join(", ");
    write!(f, "unknown protocol {:?}; expected {known}", self.0)
  }
}

impl std::error::Error for UnknownProtocol {}

impl FromStr for Protocol {
  type Err = UnknownProtocol;

  fn from_str(name: &str) -> Result<Self, Self::Err> {
    let name = if name == "web-driver" { "webdriver" } else { name };
    let known = Self::ALL.into_iter().find(|protocol| protocol.name() == name);
    known.ok_or_else(|| UnknownProtocol(name.to_owned()))
  }
}
