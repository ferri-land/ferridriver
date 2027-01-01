use std::borrow::Cow::Borrowed;

use crate::Place::OnPath;
use crate::{
  Description, Deviation, Deviations, Family, Find, Protocol, Release, Source, Tell, VersionFrom, build, lacks,
};

pub(super) static DESCRIPTION: Description = Description {
  name: Borrowed("blood-browser"),
  title: Borrowed("blood-browser"),
  aliases: Borrowed(&[]),
  session_name: None,
  family: Family::Own,
  channels: Borrowed(&[]),
  headless_channel: None,
  find: Find {
    env: Borrowed(&[Borrowed("BLOOD_BROWSER_PATH")]),
    places: Borrowed(&[OnPath(Borrowed("blood-browser"))]),
    skips_snaps: false,
  },
  release: Some(Release {
    title: Borrowed("blood-browser"),
    target: Borrowed("blood-browser"),
    dir: Borrowed("blood-browser-"),
    dir_of_playwright: None,
    pinned: None,
    source: Source::GitHub {
      repository: Borrowed("context-dot-dev/blood-browser"),
    },
    // The one for Windows is a command line without a server to drive.
    builds: Borrowed(&[
      build("linux-x64", "blood-browser-linux-x64.gz", "blood-browser"),
      build("linux-arm64", "blood-browser-linux-arm64.gz", "blood-browser"),
      build("mac-arm64", "blood-browser-macos-arm64.gz", "blood-browser"),
    ]),
    former_programs: Borrowed(&[]),
    elsewhere: Some(Borrowed("run it in WSL on Windows, and in Docker on an Intel Mac")),
  }),
  version: VersionFrom::Command(Borrowed(&[Borrowed("--version")])),
  oldest_safe: None,
  // Its product is the Chrome that it is compatible with.
  told_by: Borrowed(&[Tell::Starts {
    field: Borrowed("revision"),
    with: Borrowed("blood-browser "),
  }]),
  lacks: Borrowed(lacks::BLOOD_BROWSER),
  lacks_over: Borrowed(&[]),
  deviations: Deviations::of(&[
    Deviation::FragmentsInPatterns,
    Deviation::CrashesUnasked,
    Deviation::RealmsMadeLate,
  ]),
  deviations_over: Borrowed(&[]),
  measured: Borrowed(&[Protocol::Cdp]),
};
