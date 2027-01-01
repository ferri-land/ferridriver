use std::borrow::Cow;
use std::fmt;

use crate::{Feature, Text};

/// Something that a browser cannot do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lack {
  pub feature: Feature,
  /// Completes "it has none: ...".
  pub why: Text,
  /// What to do in place of it.
  pub instead: Option<Text>,
  /// The value it is stuck at. Who asks for that one gets what they asked for.
  pub always: Option<Text>,
}

/// The lack of `feature`, because of `why`.
#[must_use]
pub const fn no(feature: Feature, why: &'static str) -> Lack {
  Lack {
    feature,
    why: Cow::Borrowed(why),
    instead: None,
    always: None,
  }
}

/// [`no`], and `instead` to do in place of it.
#[must_use]
pub const fn no_but(feature: Feature, why: &'static str, instead: &'static str) -> Lack {
  Lack {
    feature,
    why: Cow::Borrowed(why),
    instead: Some(Cow::Borrowed(instead)),
    always: None,
  }
}

/// [`no`], where the browser always has `value`.
#[must_use]
pub const fn always(feature: Feature, why: &'static str, value: &'static str) -> Lack {
  Lack {
    feature,
    why: Cow::Borrowed(why),
    instead: None,
    always: Some(Cow::Borrowed(value)),
  }
}

/// Whether a browser has a feature.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Support {
  Yes,
  /// Its protocol has it, and nobody checked this browser.
  Unverified,
  No {
    why: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    instead: Option<Text>,
  },
}

impl Support {
  /// What `lack` leaves of it, where the browser is one that was measured or not.
  #[must_use]
  pub fn of(lack: Option<&Lack>, is_measured: bool) -> Self {
    match lack {
      None if is_measured => Self::Yes,
      None => Self::Unverified,
      Some(lack) => Self::No {
        why: lack.why.clone(),
        instead: lack.instead.clone(),
      },
    }
  }

  /// Whether it is worth asking for.
  #[must_use]
  pub const fn is_offered(&self) -> bool {
    !matches!(self, Self::No { .. })
  }
}

/// A call turned down because the browser cannot do what it asks for.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Refused {
  /// As a sentence has it: `Lightpanda`.
  pub browser: Text,
  pub feature: Feature,
  pub why: Text,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub instead: Option<Text>,
}

impl Refused {
  /// The refusal of `feature` by what is called `browser`, for the reason of `lack`.
  #[must_use]
  pub fn of(browser: Text, feature: Feature, lack: Option<&Lack>) -> Self {
    Self {
      browser,
      feature,
      why: lack.map_or(Cow::Borrowed("its protocol has no way to"), |lack| lack.why.clone()),
      instead: lack.and_then(|lack| lack.instead.clone()),
    }
  }
}

impl fmt::Display for Refused {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "{} has no {}: {}", self.browser, self.feature, self.why)?;
    match &self.instead {
      Some(instead) => write!(f, ". Instead: {instead}"),
      None => Ok(()),
    }
  }
}

impl std::error::Error for Refused {}
