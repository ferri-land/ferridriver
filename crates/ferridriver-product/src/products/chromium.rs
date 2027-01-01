use std::borrow::Cow::Borrowed;

use crate::Place::{App, Linux, OnPath, Windows};
use crate::{
  Channel, Description, Deviations, Family, Feature, Find, Newest, Place, Profile, Protocol, Release, Source,
  VersionFrom, build, lacks, no_but,
};

/// Builds made for tests come before what the user browses with: a Chrome under the management of
/// a company may be told to refuse the debugging port, and then starts as if nothing were wrong.
pub(super) static DESCRIPTION: Description = Description {
  name: Borrowed("chromium"),
  title: Borrowed("Chromium"),
  aliases: Borrowed(&[
    Borrowed("chrome"),
    Borrowed("chrome-headless-shell"),
    Borrowed("HeadlessChrome"),
    Borrowed("msedge"),
    Borrowed("MicrosoftEdge"),
  ]),
  session_name: Some(Borrowed("chrome")),
  family: Family::Chromium,
  channels: Borrowed(&[
    Channel {
      name: Borrowed("chromium"),
      title: Borrowed("Chromium"),
      aliases: Borrowed(&[Borrowed("chrome-for-testing")]),
      find: FIND,
      release: Some(CHROMIUM),
      protocol: None,
      profiles: Borrowed(&[
        ITS_OWN_PROFILE,
        profile(
          "google-chrome-for-testing",
          "Google/Chrome for Testing",
          r"Google\Chrome for Testing\User Data",
        ),
      ]),
      lacks: Borrowed(&[]),
    },
    Channel {
      name: Borrowed("chromium-headless-shell"),
      title: Borrowed("Chrome Headless Shell"),
      aliases: Borrowed(&[Borrowed("chrome-headless-shell")]),
      find: Find {
        env: Borrowed(&[Borrowed("CHROMIUM_HEADLESS_SHELL_PATH"), Borrowed("CHROMIUM_PATH")]),
        places: Borrowed(&[]),
        skips_snaps: false,
      },
      release: Some(HEADLESS_SHELL),
      protocol: None,
      profiles: Borrowed(&[]),
      lacks: Borrowed(&[no_but(Feature::Headed, "it has no windows", "use the channel chromium")]),
    },
    Channel {
      name: Borrowed("chrome"),
      title: Borrowed("Google Chrome"),
      aliases: Borrowed(&[Borrowed("stable")]),
      find: installed(&[
        Linux(Borrowed("/opt/google/chrome/chrome")),
        App(Borrowed("Google Chrome.app/Contents/MacOS/Google Chrome")),
        Windows(Borrowed(r"Google\Chrome\Application\chrome.exe")),
      ]),
      release: None,
      protocol: None,
      profiles: Borrowed(&[
        profile("google-chrome", "Google/Chrome", r"Google\Chrome\User Data"),
        ITS_OWN_PROFILE,
      ]),
      lacks: Borrowed(&[]),
    },
    Channel {
      name: Borrowed("chrome-beta"),
      title: Borrowed("Google Chrome Beta"),
      aliases: Borrowed(&[Borrowed("beta")]),
      find: installed(&[
        Linux(Borrowed("/opt/google/chrome-beta/chrome")),
        App(Borrowed("Google Chrome Beta.app/Contents/MacOS/Google Chrome Beta")),
        Windows(Borrowed(r"Google\Chrome Beta\Application\chrome.exe")),
      ]),
      release: None,
      protocol: None,
      profiles: Borrowed(&[
        profile(
          "google-chrome-beta",
          "Google/Chrome Beta",
          r"Google\Chrome Beta\User Data",
        ),
        ITS_OWN_PROFILE,
      ]),
      lacks: Borrowed(&[]),
    },
    Channel {
      name: Borrowed("chrome-dev"),
      title: Borrowed("Google Chrome Dev"),
      aliases: Borrowed(&[Borrowed("dev")]),
      find: installed(&[
        Linux(Borrowed("/opt/google/chrome-unstable/chrome")),
        App(Borrowed("Google Chrome Dev.app/Contents/MacOS/Google Chrome Dev")),
        Windows(Borrowed(r"Google\Chrome Dev\Application\chrome.exe")),
      ]),
      release: None,
      protocol: None,
      profiles: Borrowed(&[
        profile(
          "google-chrome-unstable",
          "Google/Chrome Dev",
          r"Google\Chrome Dev\User Data",
        ),
        ITS_OWN_PROFILE,
      ]),
      lacks: Borrowed(&[]),
    },
    Channel {
      name: Borrowed("chrome-canary"),
      title: Borrowed("Google Chrome Canary"),
      aliases: Borrowed(&[Borrowed("canary")]),
      find: installed(&[
        Linux(Borrowed("/opt/google/chrome-canary/chrome")),
        App(Borrowed("Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary")),
        Windows(Borrowed(r"Google\Chrome SxS\Application\chrome.exe")),
      ]),
      release: None,
      protocol: None,
      profiles: Borrowed(&[
        profile(
          "google-chrome-canary",
          "Google/Chrome Canary",
          r"Google\Chrome SxS\User Data",
        ),
        ITS_OWN_PROFILE,
      ]),
      lacks: Borrowed(&[]),
    },
    Channel {
      name: Borrowed("msedge"),
      title: Borrowed("Microsoft Edge"),
      aliases: Borrowed(&[]),
      find: installed(&[
        Linux(Borrowed("/opt/microsoft/msedge/msedge")),
        App(Borrowed("Microsoft Edge.app/Contents/MacOS/Microsoft Edge")),
        Windows(Borrowed(r"Microsoft\Edge\Application\msedge.exe")),
      ]),
      release: None,
      protocol: None,
      profiles: Borrowed(&[profile("microsoft-edge", "Microsoft Edge", r"Microsoft\Edge\User Data")]),
      lacks: Borrowed(&[]),
    },
    Channel {
      name: Borrowed("msedge-beta"),
      title: Borrowed("Microsoft Edge Beta"),
      aliases: Borrowed(&[]),
      find: installed(&[
        Linux(Borrowed("/opt/microsoft/msedge-beta/msedge")),
        App(Borrowed("Microsoft Edge Beta.app/Contents/MacOS/Microsoft Edge Beta")),
        Windows(Borrowed(r"Microsoft\Edge Beta\Application\msedge.exe")),
      ]),
      release: None,
      protocol: None,
      profiles: Borrowed(&[profile(
        "microsoft-edge-beta",
        "Microsoft Edge Beta",
        r"Microsoft\Edge Beta\User Data",
      )]),
      lacks: Borrowed(&[]),
    },
    Channel {
      name: Borrowed("msedge-dev"),
      title: Borrowed("Microsoft Edge Dev"),
      aliases: Borrowed(&[]),
      find: installed(&[
        Linux(Borrowed("/opt/microsoft/msedge-dev/msedge")),
        App(Borrowed("Microsoft Edge Dev.app/Contents/MacOS/Microsoft Edge Dev")),
        Windows(Borrowed(r"Microsoft\Edge Dev\Application\msedge.exe")),
      ]),
      release: None,
      protocol: None,
      profiles: Borrowed(&[profile(
        "microsoft-edge-dev",
        "Microsoft Edge Dev",
        r"Microsoft\Edge Dev\User Data",
      )]),
      lacks: Borrowed(&[]),
    },
    Channel {
      name: Borrowed("msedge-canary"),
      title: Borrowed("Microsoft Edge Canary"),
      aliases: Borrowed(&[]),
      find: installed(&[
        Linux(Borrowed("/opt/microsoft/msedge-canary/msedge")),
        App(Borrowed(
          "Microsoft Edge Canary.app/Contents/MacOS/Microsoft Edge Canary",
        )),
        Windows(Borrowed(r"Microsoft\Edge SxS\Application\msedge.exe")),
      ]),
      release: None,
      protocol: None,
      profiles: Borrowed(&[profile(
        "microsoft-edge-canary",
        "Microsoft Edge Canary",
        r"Microsoft\Edge SxS\User Data",
      )]),
      lacks: Borrowed(&[]),
    },
  ]),
  headless_channel: Some(Borrowed("chromium-headless-shell")),
  find: FIND,
  release: Some(CHROMIUM),
  version: VersionFrom::Command(Borrowed(&[Borrowed("--version")])),
  oldest_safe: None,
  told_by: Borrowed(&[]),
  lacks: Borrowed(lacks::CHROMIUM),
  lacks_over: Borrowed(&[]),
  deviations: Deviations::NONE,
  deviations_over: Borrowed(&[]),
  measured: Borrowed(&[Protocol::Cdp]),
};

const FIND: Find = Find {
  env: Borrowed(&[Borrowed("CHROMIUM_PATH")]),
  places: Borrowed(&[
    App(Borrowed(
      "Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
    )),
    App(Borrowed("Chromium.app/Contents/MacOS/Chromium")),
    OnPath(Borrowed("chromium-browser")),
    OnPath(Borrowed("chromium")),
    OnPath(Borrowed("google-chrome-stable")),
    OnPath(Borrowed("google-chrome")),
    OnPath(Borrowed("microsoft-edge")),
    OnPath(Borrowed("chrome")),
    App(Borrowed("Google Chrome.app/Contents/MacOS/Google Chrome")),
    App(Borrowed("Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary")),
    App(Borrowed("Microsoft Edge.app/Contents/MacOS/Microsoft Edge")),
    Linux(Borrowed("/usr/bin/chromium-browser")),
    Linux(Borrowed("/usr/bin/chromium")),
    Linux(Borrowed("/snap/bin/chromium")),
    Linux(Borrowed("/usr/bin/google-chrome-stable")),
    Linux(Borrowed("/usr/bin/google-chrome")),
    Linux(Borrowed("/usr/bin/microsoft-edge")),
    Windows(Borrowed(r"Chromium\Application\chrome.exe")),
    Windows(Borrowed(r"Google\Chrome\Application\chrome.exe")),
    Windows(Borrowed(r"Microsoft\Edge\Application\msedge.exe")),
  ]),
  skips_snaps: false,
};

const ITS_OWN_PROFILE: Profile = profile("chromium", "Chromium", r"Chromium\User Data");

const fn profile(linux: &'static str, mac: &'static str, windows: &'static str) -> Profile {
  Profile {
    linux: Borrowed(linux),
    mac: Borrowed(mac),
    windows: Borrowed(windows),
  }
}

/// Where an installer puts it, and nowhere else: a channel never means another browser.
const fn installed(places: &'static [Place]) -> Find {
  Find {
    env: Borrowed(&[]),
    places: Borrowed(places),
    skips_snaps: false,
  }
}

const CHROMIUM: Release = Release {
  title: Borrowed("Chromium"),
  target: Borrowed("chromium"),
  dir: Borrowed("chromium-"),
  dir_of_playwright: Some(Borrowed("chromium-")),
  pinned: None,
  source: CHROME_FOR_TESTING,
  builds: Borrowed(&[
    build("linux-x64", "linux64/chrome-linux64.zip", "chrome-linux64/chrome"),
    build(
      "linux-arm64",
      "linux-arm64/chrome-linux-arm64.zip",
      "chrome-linux-arm64/chrome",
    ),
    build(
      "mac-x64",
      "mac-x64/chrome-mac-x64.zip",
      "chrome-mac-x64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
    ),
    build(
      "mac-arm64",
      "mac-arm64/chrome-mac-arm64.zip",
      "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
    ),
    build("win-x64", "win64/chrome-win64.zip", "chrome-win64/chrome.exe"),
    build("win-x86", "win32/chrome-win32.zip", "chrome-win32/chrome.exe"),
  ]),
  former_programs: Borrowed(&[
    Borrowed("chrome-linux/chrome"),
    Borrowed("chrome-mac/Chromium.app/Contents/MacOS/Chromium"),
    Borrowed("chrome-win/chrome.exe"),
  ]),
  elsewhere: None,
};

const HEADLESS_SHELL: Release = Release {
  title: Borrowed("Chrome Headless Shell"),
  target: Borrowed("chromium-headless-shell"),
  dir: Borrowed("chromium-headless-shell-"),
  dir_of_playwright: Some(Borrowed("chromium_headless_shell-")),
  pinned: None,
  source: CHROME_FOR_TESTING,
  builds: Borrowed(&[
    build(
      "linux-x64",
      "linux64/chrome-headless-shell-linux64.zip",
      "chrome-headless-shell-linux64/chrome-headless-shell",
    ),
    build(
      "linux-arm64",
      "linux-arm64/chrome-headless-shell-linux-arm64.zip",
      "chrome-headless-shell-linux-arm64/chrome-headless-shell",
    ),
    build(
      "mac-x64",
      "mac-x64/chrome-headless-shell-mac-x64.zip",
      "chrome-headless-shell-mac-x64/chrome-headless-shell",
    ),
    build(
      "mac-arm64",
      "mac-arm64/chrome-headless-shell-mac-arm64.zip",
      "chrome-headless-shell-mac-arm64/chrome-headless-shell",
    ),
    build(
      "win-x64",
      "win64/chrome-headless-shell-win64.zip",
      "chrome-headless-shell-win64/chrome-headless-shell.exe",
    ),
    build(
      "win-x86",
      "win32/chrome-headless-shell-win32.zip",
      "chrome-headless-shell-win32/chrome-headless-shell.exe",
    ),
  ]),
  former_programs: Borrowed(&[Borrowed("chrome-linux/headless_shell")]),
  elsewhere: None,
};

const CHROME_FOR_TESTING: Source = Source::Url {
  newest: Newest::InPlaywright {
    name: Borrowed("chromium"),
  },
  address: Borrowed("https://storage.googleapis.com/chrome-for-testing-public/{version}/{asset}"),
};

/// The driver of a Chromium, which starts the one of its own version alone.
pub static DRIVER: Release = Release {
  title: Borrowed("ChromeDriver"),
  target: Borrowed("chromedriver"),
  dir: Borrowed("chromedriver-"),
  dir_of_playwright: None,
  pinned: None,
  source: CHROME_FOR_TESTING,
  builds: Borrowed(&[
    build(
      "linux-x64",
      "linux64/chromedriver-linux64.zip",
      "chromedriver-linux64/chromedriver",
    ),
    build(
      "linux-arm64",
      "linux-arm64/chromedriver-linux-arm64.zip",
      "chromedriver-linux-arm64/chromedriver",
    ),
    build(
      "mac-x64",
      "mac-x64/chromedriver-mac-x64.zip",
      "chromedriver-mac-x64/chromedriver",
    ),
    build(
      "mac-arm64",
      "mac-arm64/chromedriver-mac-arm64.zip",
      "chromedriver-mac-arm64/chromedriver",
    ),
    build(
      "win-x64",
      "win64/chromedriver-win64.zip",
      "chromedriver-win64/chromedriver.exe",
    ),
    build(
      "win-x86",
      "win32/chromedriver-win32.zip",
      "chromedriver-win32/chromedriver.exe",
    ),
  ]),
  former_programs: Borrowed(&[]),
  elsewhere: None,
};
