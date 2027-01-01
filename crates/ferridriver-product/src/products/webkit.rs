use std::borrow::Cow::Borrowed;

use crate::{Description, Family, Find, Protocol, Release, Source, VersionFrom, build, lacks};

pub(super) static DESCRIPTION: Description = Description {
  name: Borrowed("webkit"),
  title: Borrowed("WebKit"),
  aliases: Borrowed(&[Borrowed("webkit-playwright")]),
  session_name: None,
  family: Family::WebKit,
  channels: Borrowed(&[]),
  headless_channel: None,
  find: Find {
    env: Borrowed(&[Borrowed("FERRIDRIVER_WEBKIT")]),
    places: Borrowed(&[]),
    skips_snaps: false,
  },
  release: Some(Release {
    title: Borrowed("WebKit"),
    target: Borrowed("webkit"),
    dir: Borrowed("webkit/webkit-"),
    dir_of_playwright: Some(Borrowed("webkit-")),
    pinned: None,
    source: Source::Playwright {
      name: Borrowed("webkit"),
    },
    builds: Borrowed(&[
      build("ubuntu22.04-x64", "webkit-ubuntu-22.04.zip", PROGRAM),
      build("ubuntu22.04-arm64", "webkit-ubuntu-22.04-arm64.zip", PROGRAM),
      build("ubuntu24.04-x64", "webkit-ubuntu-24.04.zip", PROGRAM),
      build("ubuntu24.04-arm64", "webkit-ubuntu-24.04-arm64.zip", PROGRAM),
      build("ubuntu26.04-x64", "webkit-ubuntu-26.04.zip", PROGRAM),
      build("ubuntu26.04-arm64", "webkit-ubuntu-26.04-arm64.zip", PROGRAM),
      build("arch-x64", "webkit-ubuntu-24.04.zip", PROGRAM),
      build("arch-arm64", "webkit-ubuntu-24.04-arm64.zip", PROGRAM),
      build("debian12-x64", "webkit-debian-12.zip", PROGRAM),
      build("debian12-arm64", "webkit-debian-12-arm64.zip", PROGRAM),
      build("debian13-x64", "webkit-debian-13.zip", PROGRAM),
      build("debian13-arm64", "webkit-debian-13-arm64.zip", PROGRAM),
      build("mac14", "webkit-mac-14.zip", PROGRAM),
      build("mac14-arm64", "webkit-mac-14-arm64.zip", PROGRAM),
      build("mac15", "webkit-mac-15.zip", PROGRAM),
      build("mac15-arm64", "webkit-mac-15-arm64.zip", PROGRAM),
      build("mac26", "webkit-mac-26.zip", PROGRAM),
      build("mac26-arm64", "webkit-mac-26-arm64.zip", PROGRAM),
      build("win-x64", "webkit-win64.zip", "Playwright.exe"),
    ]),
    former_programs: Borrowed(&[]),
    elsewhere: None,
  }),
  // Its version is that of Safari, and only its directory tells which build of it this is.
  version: VersionFrom::Directory,
  oldest_safe: None,
  told_by: Borrowed(&[]),
  lacks: Borrowed(lacks::WEBKIT),
  lacks_over: Borrowed(&[]),
  measured: Borrowed(&[Protocol::WebKit]),
};

const PROGRAM: &str = "pw_run.sh";
