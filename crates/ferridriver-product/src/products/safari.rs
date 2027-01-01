use std::borrow::Cow::Borrowed;

use crate::Place::App;
use crate::{Description, Deviation, Deviations, Family, Find, Protocol, Release, Source, VersionFrom, build, lacks};

pub(super) static DESCRIPTION: Description = Description {
  name: Borrowed("safari"),
  title: Borrowed("Safari"),
  aliases: Borrowed(&[]),
  session_name: None,
  family: Family::WebKit,
  channels: Borrowed(&[]),
  headless_channel: None,
  find: Find {
    env: Borrowed(&[]),
    places: Borrowed(&[App(Borrowed("Safari.app/Contents/MacOS/Safari"))]),
    skips_snaps: false,
  },
  release: Some(Release {
    title: Borrowed("Safari"),
    target: Borrowed("safari"),
    dir: Borrowed("safari-"),
    dir_of_playwright: None,
    pinned: None,
    source: Source::System {
      version: Borrowed(&[Borrowed(DRIVER), Borrowed("--version")]),
    },
    builds: Borrowed(&[build("mac-x64", "", DRIVER), build("mac-arm64", "", DRIVER)]),
    former_programs: Borrowed(&[]),
    elsewhere: Some(Borrowed("connect to a Safari on a Mac from this machine")),
  }),
  version: VersionFrom::Driver(Borrowed(&[Borrowed(DRIVER), Borrowed("--version")])),
  oldest_safe: None,
  told_by: Borrowed(&[]),
  lacks: Borrowed(lacks::SAFARI),
  lacks_over: Borrowed(&[]),
  deviations: Deviations::NONE,
  deviations_over: Borrowed(&[(Protocol::Bidi, Deviations::of(&[Deviation::EventsByName]))]),
  measured: Borrowed(&[]),
};

const DRIVER: &str = "/usr/bin/safaridriver";
