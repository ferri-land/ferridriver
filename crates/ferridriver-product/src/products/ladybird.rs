use std::borrow::Cow::Borrowed;

use crate::Place::{App, Linux};
use crate::{Description, Deviations, Family, Find, Release, Source, VersionFrom, build, lacks};

pub(super) static DESCRIPTION: Description = Description {
  name: Borrowed("ladybird"),
  title: Borrowed("Ladybird"),
  aliases: Borrowed(&[]),
  session_name: None,
  family: Family::Own,
  channels: Borrowed(&[]),
  headless_channel: None,
  find: Find {
    env: Borrowed(&[Borrowed("LADYBIRD_PATH")]),
    places: Borrowed(&[
      App(Borrowed("Ladybird.app/Contents/MacOS/ladybird")),
      App(Borrowed("Ladybird.app/Contents/MacOS/Ladybird")),
      Linux(Borrowed("/opt/ladybird/bin/ladybird")),
      Linux(Borrowed("/opt/ladybird/bin/Ladybird")),
    ]),
    skips_snaps: false,
  },
  release: Some(Release {
    title: Borrowed("Ladybird"),
    target: Borrowed("ladybird"),
    dir: Borrowed("ladybird-"),
    dir_of_playwright: None,
    pinned: None,
    source: Source::Index {
      address: Borrowed("https://download.ladybird.org/releases.json"),
    },
    // The package for Linux holds its libraries too, so it runs wherever glibc is new enough.
    builds: Borrowed(&[
      build("mac-arm64", "macOS arm64", "Ladybird.app/Contents/MacOS/ladybird"),
      build("linux-x64", "apt amd64", "opt/ladybird/bin/ladybird"),
      build("linux-arm64", "apt arm64", "opt/ladybird/bin/ladybird"),
    ]),
    former_programs: Borrowed(&[
      Borrowed("Ladybird.app/Contents/MacOS/Ladybird"),
      Borrowed("opt/ladybird/bin/Ladybird"),
    ]),
    elsewhere: None,
  }),
  version: VersionFrom::Wire(Borrowed("browserVersion")),
  oldest_safe: None,
  told_by: Borrowed(&[]),
  lacks: Borrowed(lacks::LADYBIRD),
  lacks_over: Borrowed(&[]),
  deviations: Deviations::NONE,
  deviations_over: Borrowed(&[]),
  measured: Borrowed(&[]),
};
