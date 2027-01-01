use std::borrow::Cow;

use crate::{List, Text};

/// Where the builds of a browser are published, and what is in them.
#[derive(Debug, Clone)]
pub struct Release {
  /// As a sentence has it: `WebKit`.
  pub title: Text,
  /// What `ferridriver install` calls it.
  pub target: Text,
  /// Its directories in the cache, each followed by the version: `chromium-`.
  pub dir: Text,
  /// The same in Playwright's cache, where Playwright installs it too.
  pub dir_of_playwright: Option<Text>,
  /// The one build that fits this version of ferridriver. Otherwise the newest does.
  pub pinned: Option<Text>,
  pub source: Source,
  pub builds: List<Build>,
  /// Where the program was in builds of former versions, which a cache may still hold.
  pub former_programs: List<Text>,
  /// What to do on a machine that there is no build for.
  pub elsewhere: Option<Text>,
}

/// What is published for one kind of machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
  /// The machine: a system and a processor (`linux-x64`, `mac-arm64`), or the release of a
  /// system as Playwright names it (`ubuntu24.04-x64`, `mac15-arm64`).
  pub on: Text,
  /// Its name at the source. `{version}` stands for the version.
  pub asset: Text,
  /// The program, below the directory that the asset is unpacked into.
  pub program: Text,
}

/// The build on `on` that is `asset` at the source and has its program at `program`.
#[must_use]
pub const fn build(on: &'static str, asset: &'static str, program: &'static str) -> Build {
  Build {
    on: Cow::Borrowed(on),
    asset: Cow::Borrowed(asset),
    program: Cow::Borrowed(program),
  }
}

#[derive(Debug, Clone)]
pub enum Source {
  /// The builds that Playwright makes, under this name on its servers.
  Playwright { name: Text },
  /// An address with `{version}` and `{asset}` in it.
  Url { newest: Newest, address: Text },
  /// The newest release of `owner/name` on GitHub, which lists the SHA-256 of each asset. One
  /// that ends in `.gz` is the program itself, compressed.
  GitHub { repository: Text },
  /// A list of releases, newest first. An asset is `platform architecture` among the downloads of
  /// one, or `apt architecture` in the repository that the list names, each with its SHA-256.
  Index { address: Text },
  /// It comes with the system, which answers its version with this command.
  System { version: List<Text> },
}

/// Who knows the newest version.
#[derive(Debug, Clone)]
pub enum Newest {
  /// Playwright, whose next release brings this browser of its list.
  InPlaywright { name: Text },
  /// A document with the version in `field`.
  At { address: Text, field: Text },
}

impl Release {
  /// Whether it comes with the system, so that there is nothing to fetch.
  #[must_use]
  pub fn is_of_the_system(&self) -> bool {
    matches!(self.source, Source::System { .. })
  }

  /// The version that a directory in our cache is named after, if it is one of this release.
  #[must_use]
  pub fn version_in<'a>(&self, directory: &'a str) -> Option<&'a str> {
    version_after(self.prefix(), directory)
  }

  /// The directory in the cache that holds its own, where that is not the cache itself.
  #[must_use]
  pub fn parent(&self) -> Option<&str> {
    self.dir.rsplit_once('/').map(|(parent, _)| parent)
  }

  /// What the names of its directories start with.
  #[must_use]
  pub fn prefix(&self) -> &str {
    self.dir.rsplit_once('/').map_or(&*self.dir, |(_, name)| name)
  }

  /// Every place below its directory where the program may be, the present ones first.
  pub fn programs(&self) -> impl Iterator<Item = &str> {
    let present = self.builds.iter().map(|build| &*build.program);
    present.chain(self.former_programs.iter().map(|program| &**program))
  }
}

/// What follows `prefix` in `directory` where that is a version: `chromium-headless-shell-160.0`
/// is no version of `chromium-`.
#[must_use]
pub fn version_after<'a>(prefix: &str, directory: &'a str) -> Option<&'a str> {
  let version = directory.strip_prefix(prefix)?;
  let number = version.strip_prefix('v').unwrap_or(version);
  number
    .starts_with(|first: char| first.is_ascii_digit())
    .then_some(version)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_directory_belongs_to_the_release_whose_version_it_ends_in() {
    for (prefix, directory, version) in [
      ("chromium-", "chromium-161.0.8219.4", Some("161.0.8219.4")),
      ("chromium-", "chromium-headless-shell-161.0.8219.4", None),
      ("blood-browser-", "blood-browser-v0.1.14", Some("v0.1.14")),
      ("chromium-", "chromium-", None),
      ("chromium-", "chromedriver-161.0.8219.4", None),
    ] {
      assert_eq!(version_after(prefix, directory), version, "{directory}");
    }
  }
}
