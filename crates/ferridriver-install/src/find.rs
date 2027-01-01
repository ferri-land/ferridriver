//! Finding the program of a browser on this machine.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ferridriver_error::{FerriError, Result};
use ferridriver_product::{Channel, Find, Place, Product, Release};

use crate::{BrowserInstaller, cache};

/// The program of `product`, or of the `channel` of it that a user named.
///
/// A variable that names it comes first, then our cache, then Playwright's, then where an installer
/// of the system puts it. Without a channel, `headless` means the edition that has no window
/// where there is one on this machine. A channel never means another.
///
/// # Errors
///
/// For a channel the browser does not have, a variable that names no file, and a program that is
/// in none of those places, with how to get it.
pub fn locate(product: Product, channel: Option<&str>, headless: bool) -> Result<PathBuf> {
  Machine::this().locate(product, channel, headless)
}

/// The channel of `product` that a user calls `name`.
///
/// # Errors
///
/// For one it does not have.
pub fn channel_of(product: Product, name: &str) -> Result<&'static Channel> {
  product.channel(name).ok_or_else(|| {
    FerriError::invalid_argument("channel", format!("Unsupported {} channel \"{name}\"", product.name()))
  })
}

struct Machine {
  installer: BrowserInstaller,
  playwright: Option<PathBuf>,
  variable: fn(&str) -> Option<OsString>,
}

impl Machine {
  fn this() -> Self {
    Self {
      installer: BrowserInstaller::new(),
      playwright: cache::playwright_cache_dir(),
      variable: |name| std::env::var_os(name),
    }
  }

  fn locate(&self, product: Product, channel: Option<&str>, headless: bool) -> Result<PathBuf> {
    let description = product.description();
    if let Some(name) = channel {
      let channel = channel_of(product, name)?;
      let release = channel.release.as_ref();
      let found = self.look(&channel.find, release)?;
      return found.ok_or_else(|| self.missing(&channel.title, &channel.find, release));
    }
    if headless && let Some(channel) = product.headless_channel() {
      let found = self.look(&channel.find, channel.release.as_ref())?;
      if let Some(program) = found {
        return Ok(program);
      }
    }
    let release = description.release.as_ref();
    let title = release.map_or(&description.title, |release| &release.title);
    let found = self.look(&description.find, release)?;
    found.ok_or_else(|| {
      let missing = self.missing(title, &description.find, release);
      match description.channels.iter().find(|channel| channel.protocol.is_some()) {
        Some(other) => {
          FerriError::not_installed(format!("{missing}. {} has the channel \"{}\"", other.title, other.name))
        },
        None => missing,
      }
    })
  }

  fn look(&self, find: &Find, release: Option<&Release>) -> Result<Option<PathBuf>> {
    for name in &*find.env {
      let named = (self.variable)(name).filter(|path| !path.is_empty());
      if let Some(program) = named.map(PathBuf::from) {
        return if program.is_file() {
          Ok(Some(program))
        } else {
          Err(FerriError::not_installed(format!(
            "{name} names {}, where there is no program",
            program.display()
          )))
        };
      }
    }
    let in_a_cache = release.and_then(|release| {
      let ours = self.installer.installed(release);
      ours.or_else(|| cache::in_playwright_cache(self.playwright.as_deref()?, release))
    });
    Ok(in_a_cache.or_else(|| {
      self
        .candidates(find)
        .find(|program| program.is_file() && !(find.skips_snaps && is_in_a_snap(program)))
    }))
  }

  /// Every file that the places of `find` may be, in their order.
  fn candidates(&self, find: &Find) -> impl Iterator<Item = PathBuf> {
    find.places.iter().flat_map(|place| self.paths(place))
  }

  fn paths(&self, place: &Place) -> Vec<PathBuf> {
    let os = std::env::consts::OS;
    let below = |roots: &[Option<PathBuf>], path: &str| {
      let roots = roots.iter().flatten();
      roots.map(|root| root.join(path)).collect()
    };
    let variable = |name| (self.variable)(name).map(PathBuf::from);
    match place {
      Place::OnPath(name) => {
        let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let path = (self.variable)("PATH").unwrap_or_default();
        std::env::split_paths(&path).map(|dir| dir.join(&file)).collect()
      },
      Place::Linux(path) if os == "linux" => vec![PathBuf::from(&**path)],
      Place::App(path) if os == "macos" => {
        let user = variable("HOME").map(|home| home.join("Applications"));
        below(&[Some(PathBuf::from("/Applications")), user], path)
      },
      Place::Windows(path) if os == "windows" => {
        let roots = ["LOCALAPPDATA", "PROGRAMFILES", "PROGRAMFILES(X86)"];
        below(&roots.map(variable), path)
      },
      Place::Linux(_) | Place::App(_) | Place::Windows(_) => Vec::new(),
    }
  }

  fn missing(&self, title: &str, find: &Find, release: Option<&Release>) -> FerriError {
    let install = release.map(|release| format!("run `ferridriver install {}`", release.target));
    let name = find.env.first().map(|name| format!("set {name}"));
    let advice: Vec<String> = install.into_iter().chain(name).collect();
    if !advice.is_empty() {
      return FerriError::not_installed(format!("{title} is not installed: {}", advice.join(", or ")));
    }
    let place = self.candidates(find).next();
    let place = place.map_or_else(
      || "on this system".to_owned(),
      |place| format!("at {}", place.display()),
    );
    FerriError::not_installed(format!("{title} is not installed {place}"))
  }
}

/// Whether `program` runs in a snap: it is in one, it is the link that `snap` reads its name from,
/// or it is the script that a distribution puts in the place of a package.
fn is_in_a_snap(program: &Path) -> bool {
  let is_snap = |path: &Path| path.starts_with("/snap") || path == Path::new("/usr/bin/snap");
  if is_snap(program) || std::fs::canonicalize(program).is_ok_and(|real| is_snap(&real)) {
    return true;
  }
  let is_small = std::fs::metadata(program).is_ok_and(|file| file.len() < 16 * 1024);
  is_small
    && std::fs::read(program)
      .is_ok_and(|script| script.starts_with(b"#!") && String::from_utf8_lossy(&script).contains("/snap/bin/"))
}

#[cfg(test)]
mod tests {
  use ferridriver_product::products::{BLOOD_BROWSER, CHROMIUM, FIREFOX, SAFARI, WEBKIT};

  use super::*;

  /// A machine with nothing on it but `cache`.
  fn bare(cache: &Path) -> Machine {
    Machine {
      installer: BrowserInstaller::with_cache_dir(cache.to_path_buf()),
      playwright: None,
      variable: |_| None,
    }
  }

  fn install(cache: &Path, release: &Release, version: &str) -> PathBuf {
    let dir = cache.join(format!("{}{version}", release.dir));
    let program = dir.join(release.programs().next().unwrap());
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(&program, "").unwrap();
    std::fs::write(dir.join(".downloaded"), version).unwrap();
    program
  }

  #[test]
  fn a_channel_the_browser_does_not_have_is_refused() {
    let cache = tempfile::tempdir().unwrap();
    for (product, channel, said) in [
      (CHROMIUM, "acme", "Unsupported chromium channel \"acme\""),
      (FIREFOX, "chrome", "Unsupported firefox channel \"chrome\""),
      (WEBKIT, "stable", "Unsupported webkit channel \"stable\""),
    ] {
      let error = bare(cache.path()).locate(product, Some(channel), true).unwrap_err();
      assert!(error.to_string().contains(said), "{error}");
    }
  }

  #[test]
  fn a_channel_never_opens_another_browser() {
    let cache = tempfile::tempdir().unwrap();
    let chromium = CHROMIUM.description().release.as_ref().unwrap();
    let installed = install(cache.path(), chromium, "161.0");
    let machine = bare(cache.path());
    for channel in &*CHROMIUM.description().channels {
      let brand = match channel.name.split('-').next() {
        Some("msedge") => "edge",
        _ => "chrom",
      };
      match machine.locate(CHROMIUM, Some(&channel.name), false) {
        Ok(path) if channel.name == "chromium" => assert_eq!(path, installed),
        Ok(path) => {
          assert!(
            path.to_string_lossy().to_lowercase().contains(brand),
            "{}: {path:?}",
            channel.name
          );
          assert_ne!(path, installed, "{}", channel.name);
        },
        Err(error) => assert!(error.to_string().contains(&*channel.title), "{}: {error}", channel.name),
      }
    }
  }

  #[test]
  fn without_a_window_the_edition_without_one_comes_first() {
    let cache = tempfile::tempdir().unwrap();
    let machine = bare(cache.path());
    let chromium = install(cache.path(), CHROMIUM.description().release.as_ref().unwrap(), "162.0");
    assert_eq!(machine.locate(CHROMIUM, None, true).unwrap(), chromium);
    let shell = CHROMIUM.headless_channel().and_then(|shell| shell.release.as_ref());
    let shell = install(cache.path(), shell.unwrap(), "161.0");
    assert_eq!(machine.locate(CHROMIUM, None, true).unwrap(), shell);
    assert_eq!(machine.locate(CHROMIUM, None, false).unwrap(), chromium);
    assert_eq!(machine.locate(CHROMIUM, Some("chromium"), true).unwrap(), chromium);
  }

  #[test]
  fn a_variable_wins_and_one_that_names_no_file_is_an_error() {
    let cache = tempfile::tempdir().unwrap();
    install(
      cache.path(),
      BLOOD_BROWSER.description().release.as_ref().unwrap(),
      "v0.1.14",
    );
    let mut machine = bare(cache.path());
    machine.variable = |name| (name == "BLOOD_BROWSER_PATH").then(|| "/no/such/file".into());
    let error = machine.locate(BLOOD_BROWSER, None, true).unwrap_err().to_string();
    assert_eq!(
      error,
      "BLOOD_BROWSER_PATH names /no/such/file, where there is no program"
    );
    machine.variable = |name| (name == "BLOOD_BROWSER_PATH").then(|| std::env::current_exe().unwrap().into());
    assert_eq!(
      machine.locate(BLOOD_BROWSER, None, true).unwrap(),
      std::env::current_exe().unwrap()
    );
    machine.variable = |name| (name == "BLOOD_BROWSER_PATH").then(OsString::new);
    assert!(
      machine
        .locate(BLOOD_BROWSER, None, true)
        .unwrap()
        .starts_with(cache.path())
    );
  }

  #[test]
  fn what_is_missing_says_how_to_get_it() {
    let cache = tempfile::tempdir().unwrap();
    let error = |product, channel| {
      let located = bare(cache.path()).locate(product, channel, true);
      located.unwrap_err().to_string()
    };
    assert_eq!(
      error(WEBKIT, None),
      "WebKit is not installed: run `ferridriver install webkit`, or set FERRIDRIVER_WEBKIT"
    );
    assert_eq!(
      error(FIREFOX, None),
      "Playwright's Firefox is not installed: run `ferridriver install firefox`, or set FERRIDRIVER_FIREFOX. \
       Mozilla's Firefox has the channel \"moz-firefox\""
    );
    if !cfg!(target_os = "macos") {
      assert!(error(SAFARI, None).starts_with("Safari is not installed"));
    }
  }

  #[cfg(unix)]
  #[test]
  fn a_snap_is_told_by_its_path_its_link_or_its_script() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("firefox");
    std::fs::write(&script, "#!/bin/sh\nexec /snap/bin/firefox \"$@\"\n").unwrap();
    assert!(is_in_a_snap(&script));
    assert!(is_in_a_snap(Path::new("/snap/bin/firefox")));
    std::fs::write(&script, "#!/bin/sh\nexec /usr/lib/firefox/firefox \"$@\"\n").unwrap();
    assert!(!is_in_a_snap(&script));
    let link = dir.path().join("link");
    std::os::unix::fs::symlink("/usr/bin/snap", &link).unwrap();
    assert_eq!(is_in_a_snap(&link), Path::new("/usr/bin/snap").exists());
  }
}
