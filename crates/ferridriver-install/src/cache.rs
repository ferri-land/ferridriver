//! What installers already put on the machine: ferridriver's own, and
//! Playwright's, whose cache is read by the rules it is written by.
//!
//! Our own cache wins over Playwright's. Playwright replaces its builds
//! whenever a project on the machine updates it, so a launch that preferred
//! them would change browser with whatever was installed last.

use std::path::{Path, PathBuf};

use ferridriver_product::{Release, version_after};

/// The file Playwright's installer writes into a build's directory once
/// the build is completely extracted.
pub const INSTALLATION_COMPLETE: &str = "INSTALLATION_COMPLETE";

/// The same file of ours.
pub(crate) const DOWNLOADED: &str = ".downloaded";

/// Playwright's browser cache: `PLAYWRIGHT_BROWSERS_PATH` when it names a
/// directory, otherwise `ms-playwright` under the platform cache directory.
/// `PLAYWRIGHT_BROWSERS_PATH=0` keeps browsers inside an npm package, which
/// has no location outside that package, so it yields `None`.
#[must_use]
pub fn playwright_cache_dir() -> Option<PathBuf> {
  match std::env::var_os("PLAYWRIGHT_BROWSERS_PATH") {
    Some(value) if value == "0" => None,
    Some(value) if !value.is_empty() => {
      let path = PathBuf::from(value);
      if path.is_absolute() {
        Some(path)
      } else {
        std::env::current_dir().ok().map(|cwd| cwd.join(path))
      }
    },
    _ => dirs::cache_dir().map(|cache| cache.join("ms-playwright")),
  }
}

/// The program of the newest whole build of `release` in Playwright's cache.
#[must_use]
pub fn in_playwright_s(release: &Release) -> Option<PathBuf> {
  in_playwright_cache(&playwright_cache_dir()?, release)
}

/// The program of the newest whole build of `release` in `cache`, which is laid out as Playwright's.
#[must_use]
pub fn in_playwright_cache(cache: &Path, release: &Release) -> Option<PathBuf> {
  let prefix = release.dir_of_playwright.as_deref()?;
  newest(cache, prefix, INSTALLATION_COMPLETE, release).map(|(_, program)| program)
}

/// The newest whole build of `release` in `cache`, which is ours: its version and its program.
pub(crate) fn in_ours(cache: &Path, release: &Release) -> Option<(String, PathBuf)> {
  let root = release
    .parent()
    .map_or_else(|| cache.to_path_buf(), |parent| cache.join(parent));
  newest(&root, release.prefix(), DOWNLOADED, release)
}

/// A directory without its `marker` is an installation that was interrupted or is still running.
fn newest(root: &Path, prefix: &str, marker: &str, release: &Release) -> Option<(String, PathBuf)> {
  let mut builds: Vec<(String, PathBuf)> = std::fs::read_dir(root)
    .ok()?
    .filter_map(std::result::Result::ok)
    .filter_map(|entry| {
      let version = version_after(prefix, entry.file_name().to_str()?)?.to_owned();
      Some((version, entry.path()))
    })
    .filter(|(version, _)| release.pinned.as_ref().is_none_or(|pinned| pinned == version))
    .filter(|(_, dir)| dir.join(marker).is_file())
    .collect();
  builds.sort_by_key(|(version, _)| std::cmp::Reverse(version_order(version)));
  builds
    .into_iter()
    .find_map(|(version, dir)| Some((version, program_in(&dir, release)?)))
}

pub(crate) fn program_in(dir: &Path, release: &Release) -> Option<PathBuf> {
  release
    .programs()
    .map(|program| dir.join(program))
    .find(|program| program.is_file())
}

/// Where a version sorts among the others: by its runs of digits as
/// numbers, so `99.0` comes before `155.0` and `158.0` before `158.0b5`.
/// Comparing the names as text puts `99` after `155`.
pub(crate) fn version_order(name: &str) -> (Vec<u64>, String) {
  let numbers = name
    .split(|c: char| !c.is_ascii_digit())
    .filter(|run| !run.is_empty())
    .map(|run| run.parse().unwrap_or(u64::MAX))
    .collect();
  (numbers, name.to_string())
}

#[cfg(test)]
mod tests {
  use ferridriver_product::products::{BLOOD_BROWSER, CHROMIUM, FIREFOX, LADYBIRD, LIGHTPANDA, WEBKIT};
  use ferridriver_product::{Channel, Product};

  use super::*;

  fn add(cache: &Path, dir: &str, program: &str, marker: Option<&str>) {
    let program = cache.join(dir).join(program);
    std::fs::create_dir_all(program.parent().expect("parent")).expect("mkdir");
    std::fs::write(&program, b"x").expect("write");
    if let Some(marker) = marker {
      std::fs::write(cache.join(dir).join(marker), b"").expect("marker");
    }
  }

  fn release(product: Product) -> &'static Release {
    product.description().release.as_ref().expect("a release")
  }

  fn shell() -> &'static Release {
    let shell: Option<&Channel> = CHROMIUM.headless_channel();
    shell.and_then(|shell| shell.release.as_ref()).expect("a release")
  }

  fn program(release: &Release) -> &str {
    release.programs().next().expect("a program")
  }

  #[test]
  fn the_highest_revision_wins_by_number_not_by_name() {
    let cache = tempfile::tempdir().expect("tempdir");
    let chromium = release(CHROMIUM);
    for dir in ["chromium-999", "chromium-1248"] {
      add(cache.path(), dir, program(chromium), Some(INSTALLATION_COMPLETE));
    }
    let found = in_playwright_cache(cache.path(), chromium).expect("a build");
    assert!(
      found.starts_with(cache.path().join("chromium-1248")),
      "got {}",
      found.display()
    );
  }

  #[test]
  fn an_unfinished_download_is_not_a_build() {
    let cache = tempfile::tempdir().expect("tempdir");
    let chromium = release(CHROMIUM);
    add(
      cache.path(),
      "chromium-1200",
      program(chromium),
      Some(INSTALLATION_COMPLETE),
    );
    add(cache.path(), "chromium-1248", program(chromium), None);

    let found = in_playwright_cache(cache.path(), chromium).expect("a build");
    assert!(
      found.starts_with(cache.path().join("chromium-1200")),
      "got {}",
      found.display()
    );
  }

  #[test]
  fn the_headless_shell_is_not_a_headed_chromium() {
    let cache = tempfile::tempdir().expect("tempdir");
    let (chromium, shell) = (release(CHROMIUM), shell());
    for dir in ["chromium_headless_shell-1248", "chromium-headless-shell-1300"] {
      add(cache.path(), dir, program(shell), Some(INSTALLATION_COMPLETE));
      std::fs::write(cache.path().join(dir).join(DOWNLOADED), b"").expect("marker");
    }

    assert!(in_playwright_cache(cache.path(), chromium).is_none());
    assert_eq!(in_ours(cache.path(), chromium), None);
    let found = in_playwright_cache(cache.path(), shell).expect("the shell");
    assert!(
      found.starts_with(cache.path().join("chromium_headless_shell-1248")),
      "got {}",
      found.display()
    );
    let (version, _) = in_ours(cache.path(), shell).expect("the shell");
    assert_eq!(version, "1300");
  }

  #[test]
  fn a_pinned_build_counts_only_once_complete_and_only_at_its_own_revision() {
    let cache = tempfile::tempdir().expect("tempdir");
    let firefox = release(FIREFOX);
    let pinned = format!("firefox-{}", firefox.pinned.as_deref().expect("a build"));
    add(
      cache.path(),
      "firefox-9999",
      program(firefox),
      Some(INSTALLATION_COMPLETE),
    );
    add(cache.path(), &pinned, program(firefox), None);
    assert_eq!(in_playwright_cache(cache.path(), firefox), None);

    std::fs::write(cache.path().join(&pinned).join(INSTALLATION_COMPLETE), b"").expect("marker");
    assert_eq!(
      in_playwright_cache(cache.path(), firefox),
      Some(cache.path().join(&pinned).join(program(firefox)))
    );
  }

  #[test]
  fn a_build_without_its_program_is_passed_over() {
    let cache = tempfile::tempdir().expect("tempdir");
    let webkit = release(WEBKIT);
    std::fs::create_dir_all(cache.path().join("webkit-2251")).expect("build without its executable");
    std::fs::write(cache.path().join("webkit-2251").join(INSTALLATION_COMPLETE), b"").expect("marker");
    assert_eq!(in_playwright_cache(cache.path(), webkit), None);
    add(
      cache.path(),
      "webkit-2250",
      program(webkit),
      Some(INSTALLATION_COMPLETE),
    );
    assert!(in_playwright_cache(cache.path(), webkit).is_some());
  }

  #[test]
  fn finds_the_newest_build_that_was_downloaded_whole() {
    let cache = tempfile::tempdir().unwrap();
    for (version, marker) in [
      ("v0.1.9", Some(DOWNLOADED)),
      ("v0.1.10", Some(DOWNLOADED)),
      ("v0.2.0", None),
    ] {
      add(
        cache.path(),
        &format!("blood-browser-{version}"),
        "blood-browser",
        marker,
      );
    }
    let (version, found) = in_ours(cache.path(), release(BLOOD_BROWSER)).unwrap();
    assert_eq!(version, "v0.1.10");
    assert_eq!(found, cache.path().join("blood-browser-v0.1.10/blood-browser"));
    assert_eq!(in_ours(cache.path(), release(LIGHTPANDA)), None);
  }

  #[test]
  fn the_program_is_found_under_its_former_name() {
    let cache = tempfile::tempdir().unwrap();
    add(
      cache.path(),
      "ladybird-2026.47.6",
      "opt/ladybird/bin/Ladybird",
      Some(DOWNLOADED),
    );
    assert!(in_ours(cache.path(), release(LADYBIRD)).is_some());
  }

  #[test]
  fn versions_sort_by_their_numbers() {
    let mut versions = vec!["155.0.8059.39", "99.0.1", "158.0b5", "158.0", "157.0.1", "2374"];
    versions.sort_by_key(|v| version_order(v));
    assert_eq!(
      versions,
      ["99.0.1", "155.0.8059.39", "157.0.1", "158.0", "158.0b5", "2374"]
    );
  }
}
