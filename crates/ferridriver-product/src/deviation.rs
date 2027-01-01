use std::fmt;

macro_rules! deviations {
  ($($(#[doc = $what:literal])+ $variant:ident $name:literal;)*) => {
    /// A way in which a browser answers its protocol otherwise than the rest. The caller does not
    /// see it: what they asked for is there. Each has a paragraph in `docs/backend-quirks.md`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    #[repr(u8)]
    pub enum Deviation {
      $($(#[doc = $what])+ $variant,)*
    }

    impl Deviation {
      pub const ALL: &'static [Self] = &[$(Self::$variant),*];

      /// The public name: `targetsNotPaused`.
      #[must_use]
      pub const fn name(self) -> &'static str {
        match self { $(Self::$variant => $name,)* }
      }
    }
  };
}

deviations! {
  /// A new target runs at once, though it was asked to wait for the debugger.
  TargetsNotPaused "targetsNotPaused";
  /// A connection holds one browser context.
  ContextPerConnection "contextPerConnection";
  /// A pattern of `Fetch.enable` is held against an address with its fragment.
  FragmentsInPatterns "fragmentsInPatterns";
  /// A crash is told of without `Inspector.enable`, which is not answered while a script runs.
  CrashesUnasked "crashesUnasked";
  /// The name of a frame is in none of its events.
  FrameNamesMissing "frameNamesMissing";
  /// It encodes no JPEG, so ferridriver makes one from the PNG.
  JpegByUs "jpegByUs";
  /// It encodes no WebP, so ferridriver makes one from the PNG.
  WebpByUs "webpByUs";
  /// A script for every document costs each frame a realm that it would not have made.
  RealmsMadeLate "realmsMadeLate";
  /// A module of `session.subscribe` is taken and its events never come, so each is named.
  EventsByName "eventsByName";
  /// Scripts can run in the browser's own window, with its rights.
  PrivilegedScripts "privilegedScripts";
  /// A command that has no answer yet holds up every other of its session.
  OneCommandAtATime "oneCommandAtATime";
  /// Input is made in the app, whose tab in front gets it.
  NativeInput "nativeInput";
  /// A `data:` address is typed into the address field.
  DataUrlsByHand "dataUrlsByHand";
  /// A new tab has no document until it is sent somewhere, and refuses its cookies until then.
  TabsWithoutDocument "tabsWithoutDocument";
  /// The first page that a tab visits takes the place of the blank one in its history, and going
  /// back to it shows the blank one.
  FirstEntryLost "firstEntryLost";
  /// The session does not tell the version of the browser. Its user agent does.
  VersionUntold "versionUntold";
}

/// A set of deviations.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Deviations(u64);

impl Deviations {
  pub const NONE: Self = Self(0);

  const fn bit(deviation: Deviation) -> u64 {
    1 << deviation as u8
  }

  #[must_use]
  pub const fn of(deviations: &[Deviation]) -> Self {
    let (mut set, mut at) = (Self::NONE, 0);
    while at < deviations.len() {
      set.0 |= Self::bit(deviations[at]);
      at += 1;
    }
    set
  }

  #[must_use]
  pub const fn has(self, deviation: Deviation) -> bool {
    self.0 & Self::bit(deviation) != 0
  }

  #[must_use]
  pub const fn and(self, others: Self) -> Self {
    Self(self.0 | others.0)
  }

  pub fn iter(self) -> impl Iterator<Item = Deviation> {
    Deviation::ALL
      .iter()
      .copied()
      .filter(move |deviation| self.has(*deviation))
  }
}

impl fmt::Debug for Deviations {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_set().entries(self.iter().map(Deviation::name)).finish()
  }
}

/// Who deviates how.
pub mod known {
  use super::Deviation::{
    ContextPerConnection, CrashesUnasked, DataUrlsByHand, EventsByName, FirstEntryLost, FragmentsInPatterns,
    FrameNamesMissing, JpegByUs, NativeInput, OneCommandAtATime, PrivilegedScripts, RealmsMadeLate,
    TabsWithoutDocument, TargetsNotPaused, VersionUntold, WebpByUs,
  };
  use super::Deviations;

  pub const LIGHTPANDA: Deviations = Deviations::of(&[
    TargetsNotPaused,
    ContextPerConnection,
    FragmentsInPatterns,
    FrameNamesMissing,
    JpegByUs,
    WebpByUs,
    RealmsMadeLate,
  ]);

  pub const BLOOD_BROWSER: Deviations = Deviations::of(&[FragmentsInPatterns, CrashesUnasked, RealmsMadeLate]);

  /// A Firefox that ferridriver launched, and that so lets it into its own window.
  pub const FIREFOX_OF_OURS: Deviations = Deviations::of(&[PrivilegedScripts]);

  pub const SAFARI_OVER_BIDI: Deviations = Deviations::of(&[EventsByName]);

  /// Safari on a Mac.
  pub const SAFARI_ON_A_DESK: Deviations = Deviations::of(&[TabsWithoutDocument]);

  /// Safari on an iPhone or an iPad, which Appium drives.
  pub const SAFARI_ON_A_DEVICE: Deviations =
    Deviations::of(&[NativeInput, DataUrlsByHand, FirstEntryLost, VersionUntold]);

  /// Every browser over classic `WebDriver`.
  pub const OVER_WEBDRIVER: Deviations = Deviations::of(&[OneCommandAtATime]);
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn each_has_a_paragraph_in_the_guide_to_backend_quirks() {
    let guide = include_str!("../../../docs/backend-quirks.md");
    for deviation in Deviation::ALL {
      let heading = format!("`{}`", deviation.name());
      assert!(guide.contains(&heading), "{heading} is not in docs/backend-quirks.md");
    }
  }

  #[test]
  fn somebody_has_each() {
    let known = [
      known::LIGHTPANDA,
      known::BLOOD_BROWSER,
      known::FIREFOX_OF_OURS,
      known::SAFARI_OVER_BIDI,
      known::SAFARI_ON_A_DESK,
      known::SAFARI_ON_A_DEVICE,
      known::OVER_WEBDRIVER,
    ];
    let all = known.into_iter().fold(Deviations::NONE, Deviations::and);
    assert_eq!(all, Deviations::of(Deviation::ALL));
  }
}
