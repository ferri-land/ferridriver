use std::borrow::Cow::Borrowed;

use crate::Place::{App, Linux, OnPath, Windows};
use crate::{
  Channel, Description, Deviations, Family, Find, Newest, Protocol, Release, Source, VersionFrom, build, lacks,
};

/// Without a channel it is the one that Playwright builds, which alone speaks Juggler. Mozilla's are
/// channels.
pub(super) static DESCRIPTION: Description = Description {
  name: Borrowed("firefox"),
  title: Borrowed("Firefox"),
  aliases: Borrowed(&[]),
  session_name: None,
  family: Family::Gecko,
  channels: Borrowed(&[
    Channel {
      name: Borrowed("moz-firefox"),
      title: Borrowed("Mozilla's Firefox"),
      aliases: Borrowed(&[]),
      find: Find {
        env: Borrowed(&[Borrowed("FIREFOX_PATH")]),
        places: Borrowed(&[
          App(Borrowed("Firefox.app/Contents/MacOS/firefox")),
          App(Borrowed("Firefox Nightly.app/Contents/MacOS/firefox")),
          App(Borrowed("Firefox Developer Edition.app/Contents/MacOS/firefox")),
          Linux(Borrowed("/usr/bin/firefox")),
          Linux(Borrowed("/usr/bin/firefox-esr")),
          Linux(Borrowed("/usr/lib/firefox/firefox")),
          Linux(Borrowed("/usr/lib64/firefox/firefox")),
          Windows(Borrowed(r"Mozilla Firefox\firefox.exe")),
          OnPath(Borrowed("firefox")),
        ]),
        // A snap keeps its debugging port to itself and never prints where it is.
        skips_snaps: true,
      },
      release: Some(Release {
        title: Borrowed("Mozilla's Firefox"),
        target: Borrowed("moz-firefox"),
        dir: Borrowed("firefox-"),
        dir_of_playwright: None,
        pinned: None,
        source: Source::Url {
          newest: Newest::At {
            address: Borrowed("https://product-details.mozilla.org/1.0/firefox_versions.json"),
            field: Borrowed("LATEST_FIREFOX_VERSION"),
          },
          address: Borrowed("https://archive.mozilla.org/pub/firefox/releases/{version}/{asset}"),
        },
        builds: Borrowed(&[
          build(
            "linux-x64",
            "linux-x86_64/en-US/firefox-{version}.tar.xz",
            "firefox/firefox",
          ),
          build(
            "linux-arm64",
            "linux-aarch64/en-US/firefox-{version}.tar.xz",
            "firefox/firefox",
          ),
          build("mac-x64", MAC, "Firefox.app/Contents/MacOS/firefox"),
          build("mac-arm64", MAC, "Firefox.app/Contents/MacOS/firefox"),
          build("win-x64", "win64/en-US/Firefox Setup {version}.exe", "core/firefox.exe"),
          build(
            "win-arm64",
            "win64-aarch64/en-US/Firefox Setup {version}.exe",
            "core/firefox.exe",
          ),
          build("win-x86", "win32/en-US/Firefox Setup {version}.exe", "core/firefox.exe"),
        ]),
        former_programs: Borrowed(&[]),
        elsewhere: None,
      }),
      protocol: Some(Protocol::Bidi),
      profiles: Borrowed(&[]),
      lacks: Borrowed(&[]),
    },
    Channel {
      name: Borrowed("moz-firefox-beta"),
      title: Borrowed("Firefox Beta"),
      aliases: Borrowed(&[]),
      find: Find {
        env: Borrowed(&[]),
        places: Borrowed(&[
          Linux(Borrowed("/opt/firefox-beta/firefox")),
          App(Borrowed("Firefox.app/Contents/MacOS/firefox")),
          Windows(Borrowed(r"Mozilla Firefox\firefox.exe")),
        ]),
        skips_snaps: true,
      },
      release: None,
      protocol: Some(Protocol::Bidi),
      profiles: Borrowed(&[]),
      lacks: Borrowed(&[]),
    },
    Channel {
      name: Borrowed("moz-firefox-nightly"),
      title: Borrowed("Firefox Nightly"),
      aliases: Borrowed(&[]),
      find: Find {
        env: Borrowed(&[]),
        places: Borrowed(&[
          Linux(Borrowed("/opt/firefox-nightly/firefox")),
          App(Borrowed("Firefox Nightly.app/Contents/MacOS/firefox")),
          Windows(Borrowed(r"Firefox Nightly\firefox.exe")),
        ]),
        skips_snaps: true,
      },
      release: None,
      protocol: Some(Protocol::Bidi),
      profiles: Borrowed(&[]),
      lacks: Borrowed(&[]),
    },
  ]),
  headless_channel: None,
  find: Find {
    env: Borrowed(&[Borrowed("FERRIDRIVER_FIREFOX")]),
    places: Borrowed(&[]),
    skips_snaps: false,
  },
  release: Some(Release {
    title: Borrowed("Playwright's Firefox"),
    target: Borrowed("firefox"),
    dir: Borrowed("firefox/firefox-"),
    dir_of_playwright: Some(Borrowed("firefox-")),
    // It refuses a command with a field that it does not know, so the build and the protocol of
    // `ferridriver-juggler-proto` change together.
    pinned: Some(Borrowed("1589")),
    source: Source::Playwright {
      name: Borrowed("firefox"),
    },
    builds: Borrowed(&[
      build("ubuntu22.04-x64", "firefox-ubuntu-22.04.zip", "firefox/firefox"),
      build("ubuntu22.04-arm64", "firefox-ubuntu-22.04-arm64.zip", "firefox/firefox"),
      build("ubuntu24.04-x64", "firefox-ubuntu-24.04.zip", "firefox/firefox"),
      build("ubuntu24.04-arm64", "firefox-ubuntu-24.04-arm64.zip", "firefox/firefox"),
      build("ubuntu26.04-x64", "firefox-ubuntu-24.04.zip", "firefox/firefox"),
      build("ubuntu26.04-arm64", "firefox-ubuntu-24.04-arm64.zip", "firefox/firefox"),
      build("arch-x64", "firefox-ubuntu-24.04.zip", "firefox/firefox"),
      build("arch-arm64", "firefox-ubuntu-24.04-arm64.zip", "firefox/firefox"),
      build("debian12-x64", "firefox-debian-12.zip", "firefox/firefox"),
      build("debian12-arm64", "firefox-debian-12-arm64.zip", "firefox/firefox"),
      build("debian13-x64", "firefox-debian-13.zip", "firefox/firefox"),
      build("debian13-arm64", "firefox-debian-13-arm64.zip", "firefox/firefox"),
      build("mac14", "firefox-mac.zip", MAC_PROGRAM),
      build("mac14-arm64", "firefox-mac-arm64.zip", MAC_PROGRAM),
      build("mac15", "firefox-mac.zip", MAC_PROGRAM),
      build("mac15-arm64", "firefox-mac-arm64.zip", MAC_PROGRAM),
      build("mac26", "firefox-mac.zip", MAC_PROGRAM),
      build("mac26-arm64", "firefox-mac-arm64.zip", MAC_PROGRAM),
      build("win-x64", "firefox-win64.zip", "firefox/firefox.exe"),
    ]),
    former_programs: Borrowed(&[]),
    elsewhere: None,
  }),
  version: VersionFrom::Command(Borrowed(&[Borrowed("--version")])),
  oldest_safe: None,
  told_by: Borrowed(&[]),
  lacks: Borrowed(lacks::FIREFOX),
  lacks_over: Borrowed(&[(Protocol::Bidi, Borrowed(lacks::FIREFOX_OVER_BIDI))]),
  deviations: Deviations::NONE,
  deviations_over: Borrowed(&[]),
  measured: Borrowed(&[Protocol::Juggler, Protocol::Bidi]),
};

const MAC: &str = "mac/en-US/Firefox {version}.dmg";

const MAC_PROGRAM: &str = "firefox/Nightly.app/Contents/MacOS/firefox";
