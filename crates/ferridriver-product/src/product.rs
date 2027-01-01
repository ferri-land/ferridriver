use std::borrow::Cow;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Channel, Description, Deviations, Feature, Features, Lack, Protocol, Refused, Release, Support, products};

/// A browser: one address for one description.
#[derive(Clone, Copy)]
pub struct Product(pub(crate) &'static Description);

impl Product {
  /// Every browser, in the order that help and errors list them.
  pub const ALL: [Self; 7] = products::ALL;

  /// The one that is meant where nobody names any.
  pub const DEFAULT: Self = products::CHROMIUM;

  #[must_use]
  pub const fn description(self) -> &'static Description {
    self.0
  }

  /// What a user writes: `blood-browser`.
  #[must_use]
  pub fn name(self) -> &'static str {
    &self.0.name
  }

  /// What a sentence calls it: `Firefox`.
  #[must_use]
  pub fn title(self) -> &'static str {
    &self.0.title
  }

  /// The name that a `WebDriver` session with it is asked for by.
  #[must_use]
  pub fn session_name(self) -> &'static str {
    self.0.session_name.as_deref().unwrap_or_else(|| self.name())
  }

  /// The one that a user calls `name`.
  #[must_use]
  pub fn named(name: &str) -> Option<Self> {
    Self::ALL.into_iter().find(|product| product.name() == name)
  }

  /// The one that calls itself `name`, in whichever case. What a user wrote is for
  /// [`Self::named`]: there `chrome` is a channel.
  #[must_use]
  pub fn called(name: &str) -> Option<Self> {
    let is_it = |known: &str| known.eq_ignore_ascii_case(name);
    Self::ALL
      .into_iter()
      .find(|product| is_it(product.name()) || product.0.aliases.iter().any(|alias| is_it(alias)))
  }

  /// The one that runs already and `told` these fields of itself, its name among them as
  /// `browserName`. What it says that no other does counts for more than what the caller `named`,
  /// and that for more than the name, which is often that of another.
  #[must_use]
  pub fn recognise<'a>(told: impl Fn(&str) -> Option<&'a str>, named: Option<Self>) -> Option<Self> {
    let fits = |product: &Self| product.0.told_by.iter().any(|tell| tell.fits(&told));
    let recognised = Self::ALL.into_iter().find(fits);
    recognised
      .or(named)
      .or_else(|| told("browserName").and_then(Self::called))
  }

  /// The version that one which is recognised `told` with what it is recognised by.
  #[must_use]
  pub fn version_told<'a>(self, told: impl Fn(&str) -> Option<&'a str>) -> Option<&'a str> {
    self.0.told_by.iter().find_map(|tell| tell.rest(&told))
  }

  /// The channel that a user calls `name`.
  #[must_use]
  pub fn channel(self, name: &str) -> Option<&'static Channel> {
    self.0.channels.iter().find(|channel| channel.is_called(name))
  }

  /// The channel that is meant over `protocol` where none is named.
  #[must_use]
  pub fn channel_over(self, protocol: Protocol) -> Option<&'static Channel> {
    self
      .0
      .channels
      .iter()
      .find(|channel| channel.protocol == Some(protocol))
  }

  /// The channel that is meant without a window where none is named.
  #[must_use]
  pub fn headless_channel(self) -> Option<&'static Channel> {
    self.channel(self.0.headless_channel.as_deref()?)
  }

  /// What `ferridriver install` can fetch of it: itself, then its channels.
  pub fn releases(self) -> impl Iterator<Item = &'static Release> {
    let own = self.0.release.as_ref();
    let channels = self.0.channels.iter().filter_map(|channel| channel.release.as_ref());
    own
      .into_iter()
      .chain(channels.filter(move |release| own.is_none_or(|own| own.target != release.target)))
  }

  /// The one with a release that `ferridriver install` calls `target`.
  #[must_use]
  pub fn with_target(target: &str) -> Option<(Self, &'static Release)> {
    let releases = Self::ALL
      .into_iter()
      .flat_map(|product| product.releases().map(move |release| (product, release)));
    releases.into_iter().find(|(_, release)| release.target == target)
  }

  /// What it lacks whichever protocol drives it.
  #[must_use]
  pub fn lacks(self) -> &'static [Lack] {
    &self.0.lacks
  }

  /// What it lacks over `protocol`, each with its reason.
  pub fn lacks_over(self, protocol: Protocol) -> impl Iterator<Item = &'static Lack> {
    let over = self.0.lacks_over.iter().filter(move |(over, _)| *over == protocol);
    self
      .lacks()
      .iter()
      .chain(over.flat_map(|(_, lacks)| lacks.iter()))
      .chain(protocol.lacks().iter().copied().flatten())
  }

  /// How it differs from what others make of `protocol`. What only a running one tells is not in it.
  #[must_use]
  pub fn deviations(self, protocol: Protocol) -> Deviations {
    let over = self.0.deviations_over.iter().filter(|(over, _)| *over == protocol);
    over.fold(self.0.deviations.and(protocol.deviations()), |all, (_, deviations)| {
      all.and(*deviations)
    })
  }

  /// Everything it can do when it is driven over `protocol`. What only a running one tells is
  /// not in it.
  #[must_use]
  pub fn features(self, protocol: Protocol) -> Features {
    self
      .lacks_over(protocol)
      .fold(Features::ALL, |features, lack| features.without(lack.feature))
  }

  /// Whether it can do this over `protocol`. What only a running one tells, such as that it is on
  /// a phone, is for that one to say.
  #[must_use]
  pub fn support(self, protocol: Protocol, feature: Feature) -> Support {
    Support::of(self.lack(protocol, feature), self.is_measured(protocol))
  }

  /// Whether the end-to-end suite has run against it over `protocol`, and not only the code of the
  /// protocol been read.
  #[must_use]
  pub fn is_measured(self, protocol: Protocol) -> bool {
    self.0.measured.contains(&protocol)
  }

  /// [`Self::support`] as an error.
  ///
  /// # Errors
  ///
  /// [`Refused`], with why and what to do instead.
  pub fn require(self, protocol: Protocol, feature: Feature) -> Result<(), Refused> {
    match self.lack(protocol, feature) {
      Some(_) => Err(self.refused(protocol, feature)),
      None => Ok(()),
    }
  }

  /// The refusal of `feature` over `protocol`.
  #[must_use]
  pub fn refused(self, protocol: Protocol, feature: Feature) -> Refused {
    Refused::of(Cow::Borrowed(self.title()), feature, self.lack(protocol, feature))
  }

  fn lack(self, protocol: Protocol, feature: Feature) -> Option<&'static Lack> {
    self.lacks_over(protocol).find(|lack| lack.feature == feature)
  }

  /// The only mode it has, where that is no choice: `Some(true)` for headless.
  #[must_use]
  pub fn only_headless(self) -> Option<bool> {
    let lacks = |feature| self.lacks().iter().any(|lack| lack.feature == feature);
    if lacks(Feature::Headed) {
      Some(true)
    } else {
      lacks(Feature::Headless).then_some(false)
    }
  }

  /// Whether it has no window to show.
  #[must_use]
  pub fn is_headless_only(self) -> bool {
    self.only_headless() == Some(true)
  }
}

/// What a name stands for where it may be one of a browser or of a channel, as in
/// `skip = "chrome-beta"`.
#[derive(Debug, Clone, Copy)]
pub enum Named {
  Browser(Product),
  Channel(&'static Channel),
}

impl Named {
  /// Every name that is known, in the order that help lists them.
  pub fn all() -> impl Iterator<Item = (&'static str, Self)> {
    let browsers = Product::ALL.into_iter().flat_map(|product| {
      let session_name = Some(product.session_name()).filter(|name| Product::named(name).is_none());
      let names = [Some(product.name()), session_name];
      names
        .into_iter()
        .flatten()
        .map(move |name| (name, Self::Browser(product)))
    });
    let channels = Product::ALL.into_iter().flat_map(|product| &*product.0.channels);
    browsers.chain(channels.map(|channel| (&*channel.name, Self::Channel(channel))))
  }

  #[must_use]
  pub fn by(name: &str) -> Option<Self> {
    Self::all().find(|(known, _)| *known == name).map(|(_, named)| named)
  }
}

impl PartialEq for Product {
  fn eq(&self, other: &Self) -> bool {
    std::ptr::eq(self.0, other.0)
  }
}

impl Eq for Product {}

impl Hash for Product {
  fn hash<H: Hasher>(&self, state: &mut H) {
    std::ptr::from_ref(self.0).hash(state);
  }
}

impl fmt::Debug for Product {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "Product({})", self.name())
  }
}

impl fmt::Display for Product {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(self.name())
  }
}

/// No browser has this name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownBrowser(String);

impl fmt::Display for UnknownBrowser {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let known = Product::ALL.map(Product::name).join(", ");
    write!(f, "unknown browser {:?}; expected one of {known}", self.0)
  }
}

impl std::error::Error for UnknownBrowser {}

impl FromStr for Product {
  type Err = UnknownBrowser;

  fn from_str(name: &str) -> Result<Self, Self::Err> {
    Self::named(name).ok_or_else(|| UnknownBrowser(name.to_owned()))
  }
}

impl Serialize for Product {
  fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(self.name())
  }
}

impl<'de> Deserialize<'de> for Product {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    let name = Cow::<str>::deserialize(deserializer)?;
    name.parse().map_err(serde::de::Error::custom)
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use products::{BLOOD_BROWSER, CHROMIUM, FIREFOX, LIGHTPANDA, SAFARI, WEBKIT};

  #[test]
  fn a_name_is_one_browser_and_goes_through_serde() {
    for product in Product::ALL {
      assert_eq!(product.name().parse(), Ok(product));
      let json = serde_json::to_string(&product).unwrap();
      assert_eq!(json, format!("\"{}\"", product.name()));
      assert_eq!(serde_json::from_str::<Product>(&json).unwrap(), product);
      assert_eq!(Product::ALL.iter().filter(|other| **other == product).count(), 1);
    }
  }

  #[test]
  fn chrome_is_the_browser_and_its_other_editions_are_channels() {
    let browser = |name| match Named::by(name) {
      Some(Named::Browser(product)) => Some(product),
      _ => None,
    };
    let channel = |name| match Named::by(name) {
      Some(Named::Channel(channel)) => Some(&*channel.name),
      _ => None,
    };
    assert_eq!(browser("chrome"), Some(CHROMIUM));
    assert_eq!(browser("chromium"), Some(CHROMIUM));
    assert_eq!(browser("blood-browser"), Some(BLOOD_BROWSER));
    for name in ["msedge", "chrome-beta", "chrome-canary", "moz-firefox"] {
      assert_eq!(channel(name), Some(name));
    }
    assert!(Named::by("opera").is_none());
  }

  #[test]
  fn an_unknown_name_is_told_what_is_known() {
    let error = "opera".parse::<Product>().unwrap_err().to_string();
    assert_eq!(
      error,
      "unknown browser \"opera\"; expected one of chromium, firefox, webkit, safari, ladybird, lightpanda, \
       blood-browser"
    );
    assert!("chrome".parse::<Product>().is_err(), "a channel is no browser");
  }

  #[test]
  fn names_of_channels_targets_and_aliases_mean_one_thing_each() {
    let mut aliases = Vec::new();
    let mut targets = Vec::new();
    for product in Product::ALL {
      let description = product.description();
      aliases.push(product.name().to_ascii_lowercase());
      aliases.extend(description.aliases.iter().map(|alias| alias.to_ascii_lowercase()));
      targets.extend(product.releases().map(|release| release.target.to_string()));
      let mut channels: Vec<_> = description
        .channels
        .iter()
        .flat_map(|channel| std::iter::once(&channel.name).chain(channel.aliases.iter()))
        .collect();
      let count = channels.len();
      channels.sort();
      channels.dedup();
      assert_eq!(channels.len(), count, "{product}");
      assert_eq!(
        description.headless_channel.is_some(),
        product.headless_channel().is_some(),
        "{product}"
      );
    }
    for names in [&mut aliases, &mut targets] {
      let count = names.len();
      names.sort();
      names.dedup();
      assert_eq!(names.len(), count, "{names:?}");
    }
  }

  #[test]
  fn a_running_browser_is_recognised_by_what_it_says() {
    let recognise = |told: &[(&str, &'static str)]| {
      Product::recognise(
        |field| told.iter().find(|(name, _)| *name == field).map(|(_, value)| *value),
        None,
      )
    };
    assert_eq!(recognise(&[("revision", "blood-browser 0.1.14")]), Some(BLOOD_BROWSER));
    assert_eq!(
      recognise(&[("browserName", "chrome"), ("revision", "blood-browser 0.1.14")]),
      Some(BLOOD_BROWSER)
    );
    for (name, product) in [
      ("chrome", CHROMIUM),
      ("chrome-headless-shell", CHROMIUM),
      ("msedge", CHROMIUM),
      ("MicrosoftEdge", CHROMIUM),
      ("firefox", FIREFOX),
      ("Safari", SAFARI),
      ("webkit", WEBKIT),
    ] {
      assert_eq!(recognise(&[("browserName", name)]), Some(product), "{name}");
    }
    let chrome = |field: &str| (field == "browserName").then_some("Chrome");
    assert_eq!(Product::recognise(chrome, Some(LIGHTPANDA)), Some(LIGHTPANDA));
    let blood_browser = |field: &str| (field == "revision").then_some("blood-browser 0.1.14");
    assert_eq!(Product::recognise(blood_browser, Some(CHROMIUM)), Some(BLOOD_BROWSER));
    assert_eq!(BLOOD_BROWSER.version_told(blood_browser), Some("0.1.14"));
    assert_eq!(CHROMIUM.version_told(blood_browser), None);
    assert_eq!(recognise(&[("browserName", "Servo"), ("revision", "@abc")]), None);
  }

  #[test]
  fn a_session_is_asked_for_by_the_name_its_driver_knows() {
    assert_eq!(CHROMIUM.session_name(), "chrome");
    assert_eq!(FIREFOX.session_name(), "firefox");
    assert_eq!(SAFARI.session_name(), "safari");
    assert_eq!(WEBKIT.session_name(), "safari");
    for product in Product::ALL {
      let named = Named::by(product.name());
      assert!(
        matches!(named, Some(Named::Browser(found)) if found == product),
        "{product}"
      );
    }
  }

  #[test]
  fn a_channel_may_bring_its_protocol() {
    let mozilla = FIREFOX.channel_over(Protocol::Bidi).unwrap();
    assert_eq!(mozilla.name, "moz-firefox");
    assert!(FIREFOX.channel_over(Protocol::Juggler).is_none());
    assert!(CHROMIUM.channel("chrome-for-testing").is_some());
    assert!(CHROMIUM.channel("acme").is_none());
  }

  #[test]
  fn the_modes_follow_from_the_lacks() {
    assert_eq!(CHROMIUM.only_headless(), None);
    assert_eq!(LIGHTPANDA.only_headless(), Some(true));
    assert_eq!(SAFARI.only_headless(), Some(false));
  }
}
