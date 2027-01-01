use std::borrow::Cow::Borrowed;

use crate::Place::OnPath;
use crate::{Description, Deviation, Deviations, Family, Find, Protocol, Release, Source, VersionFrom, build, lacks};

pub(super) static DESCRIPTION: Description = Description {
  name: Borrowed("lightpanda"),
  title: Borrowed("Lightpanda"),
  aliases: Borrowed(&[]),
  session_name: None,
  family: Family::Own,
  channels: Borrowed(&[]),
  headless_channel: None,
  find: Find {
    env: Borrowed(&[Borrowed("LIGHTPANDA_PATH")]),
    places: Borrowed(&[OnPath(Borrowed("lightpanda"))]),
    skips_snaps: false,
  },
  release: Some(Release {
    title: Borrowed("Lightpanda"),
    target: Borrowed("lightpanda"),
    dir: Borrowed("lightpanda-"),
    dir_of_playwright: None,
    pinned: None,
    source: Source::GitHub {
      repository: Borrowed("lightpanda-io/browser"),
    },
    builds: Borrowed(&[
      build("linux-x64", "lightpanda-x86_64-linux", "lightpanda"),
      build("linux-arm64", "lightpanda-aarch64-linux", "lightpanda"),
      build("mac-x64", "lightpanda-x86_64-macos", "lightpanda"),
      build("mac-arm64", "lightpanda-aarch64-macos", "lightpanda"),
    ]),
    former_programs: Borrowed(&[]),
    elsewhere: Some(Borrowed("run it in WSL on Windows")),
  }),
  version: VersionFrom::Command(Borrowed(&[Borrowed("version")])),
  // Up to there any web page can drive it.
  oldest_safe: Some(Borrowed("1.0.4")),
  told_by: Borrowed(&[]),
  lacks: Borrowed(lacks::LIGHTPANDA),
  lacks_over: Borrowed(&[]),
  deviations: Deviations::of(&[
    Deviation::TargetsNotPaused,
    Deviation::ContextPerConnection,
    Deviation::EndsBySignal,
    Deviation::FragmentsInPatterns,
    Deviation::FrameNamesMissing,
    Deviation::JpegByUs,
    Deviation::WebpByUs,
    Deviation::RealmsMadeLate,
  ]),
  deviations_over: Borrowed(&[]),
  measured: Borrowed(&[Protocol::Cdp]),
};
