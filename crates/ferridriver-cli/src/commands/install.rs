//! `ferridriver install` — download browser builds into the local cache.
//!
//! The progress callback fires once per HTTP chunk, so the previous
//! `eprintln!` per event turned a ~150MB browser download into thousands of
//! scrollback lines and hid whichever step actually failed. Chunks now feed a
//! throttled single-line bar (inert when there is no terminal), and each phase
//! leaves exactly one summary line behind.

use std::sync::Mutex;

use ferridriver::install::{BrowserInstaller, FFMPEG, InstallProgress, Release};
use ferridriver::products::chromium;
use ferridriver::{Family, Product};

use crate::cli;
use crate::ui;

/// What this command fetches beside the releases of the browsers, and in the same way: the driver
/// of a Chromium, the accessibility engine, the video encoder, and what devices need.
const BESIDE: [(&str, Target); 6] = [
  ("chromedriver", Target::Chromedriver),
  ("axe", Target::Axe),
  ("ffmpeg", Target::Release(&FFMPEG)),
  ("android", Target::Android),
  ("android-driver", Target::AndroidDriver),
  ("ios", Target::Ios),
];

#[derive(Clone, Copy)]
enum Target {
  Release(&'static Release),
  Chromedriver,
  Axe,
  Android,
  AndroidDriver,
  Ios,
}

impl Target {
  /// Everything that can be asked for, in the order that an error lists it.
  fn known() -> impl Iterator<Item = (&'static str, Self)> {
    let releases = Product::ALL.into_iter().flat_map(Product::releases);
    releases
      .map(|release| (&*release.target, Self::Release(release)))
      .chain(BESIDE)
  }

  fn named(name: &str) -> anyhow::Result<Self> {
    let known = Self::known().find(|(known, _)| *known == name);
    known.map(|(_, target)| target).ok_or_else(|| {
      let known: Vec<&str> = Self::known().map(|(known, _)| known).collect();
      anyhow::anyhow!("unknown target {name:?} (expected one of: {})", known.join(", "))
    })
  }

  /// What is installed into a directory for each of its versions.
  fn release(self) -> Option<&'static Release> {
    match self {
      Self::Release(release) => Some(release),
      Self::Chromedriver => Some(&chromium::DRIVER),
      Self::Axe | Self::Android | Self::AndroidDriver | Self::Ios => None,
    }
  }
}

pub(crate) async fn run(args: cli::InstallArgs) -> anyhow::Result<()> {
  let browsers = expand_install_browsers(args.browsers);
  let targets = browsers
    .iter()
    .map(|browser| Target::named(browser))
    .collect::<anyhow::Result<Vec<Target>>>()?;

  let installer = BrowserInstaller::new();
  let mut on_disk: Vec<Installed> = Vec::new();

  if args.with_deps {
    let phase = Phase::new("system dependencies");
    let named = browsers.iter().filter_map(|browser| Product::with_target(browser));
    let families: Vec<Family> = named.map(|(product, _)| product.description().family).collect();
    installer.install_system_deps(&families, phase.callback()).await?;
    phase.finish();
  }

  for (browser, target) in browsers.iter().zip(targets) {
    let phase = Phase::new(browser);
    let outcome = match target {
      Target::Release(release) => match installer.install(release, phase.callback()).await {
        Ok(path) if release.is_of_the_system() => opens(browser).await.map(|()| path),
        outcome => outcome,
      },
      Target::Chromedriver => installer.install_chromedriver(phase.callback()).await,
      Target::Ios => installer.install_ios(phase.callback()).await,
      Target::Axe => installer.install_axe_core(phase.callback()).await,
      Target::AndroidDriver => installer.install_android_driver(phase.callback()).await,
      Target::Android => {
        installer
          .install_android(
            &ferridriver::android::AndroidOptions {
              api_level: args.android_api_level,
              sdk_path: args.android_sdk.clone(),
              accept_licenses: args.accept_licenses,
              ..Default::default()
            },
            phase.callback(),
          )
          .await
      },
    };
    // The bar owns the line the failure has to be readable on, so it closes
    // itself before the error propagates and `main` prints it.
    if let Err(error) = outcome {
      phase.finish_failed();
      return Err(anyhow::anyhow!("installing {browser}: {error}"));
    }
    let Some((version, path)) = phase.finish() else {
      continue;
    };
    // What this version replaced is cleared out only once it is in
    // place, and never when the caller asked to keep it.
    let removed = match target.release() {
      Some(release) if !args.no_remove => installer
        .remove_older_versions(release, &version)
        .await
        .map_err(|error| anyhow::anyhow!("removing older {browser} versions: {error}"))?,
      _ => Vec::new(),
    };
    for gone in &removed {
      ui::note(&format!(
        "removed {browser} {} {}",
        gone.version,
        ui::dim(&ui::short_path(&gone.path, 60))
      ));
    }
    on_disk.push(Installed {
      browser: browser.clone(),
      path,
      removed: removed.into_iter().map(|gone| gone.version).collect(),
    });
  }

  if ui::json() {
    let payload: Vec<serde_json::Value> = on_disk
      .iter()
      .map(|done| serde_json::json!({ "browser": done.browser, "path": done.path, "removed": done.removed }))
      .collect();
    return ui::print_json(&payload);
  }
  ui::next_steps(&[
    ("check the setup", "ferridriver doctor".to_string()),
    ("run a suite", "ferridriver test".to_string()),
  ]);
  Ok(())
}

/// Open a browser of the system and close it again: whether it lets itself be automated is only
/// told by asking it to.
async fn opens(target: &str) -> ferridriver::error::Result<()> {
  let Some((product, _)) = Product::with_target(target) else {
    return Ok(());
  };
  let browser = ferridriver::BrowserType::of(product).launch().headless(false).await?;
  browser.close().await
}

/// One target this run left on disk, and the versions it replaced.
struct Installed {
  browser: String,
  path: String,
  removed: Vec<String>,
}

/// What a phase turned out to have done, read back once it ends.
enum Outcome {
  /// System packages went in; there is no path to report.
  Deps,
  /// A browser is on disk at `path`, either fetched now or already there.
  Browser { version: String, path: String },
}

/// One installer step, and the progress line it owns.
///
/// The installer takes `impl Fn(InstallProgress)` — a shared, non-mut
/// callback it may call from anywhere in the download — so the bar's mutable
/// state sits behind a mutex rather than being threaded through as `&mut`.
struct Phase {
  bar: Mutex<ui::Progress>,
  outcome: Mutex<Option<Outcome>>,
  label: String,
}

impl Phase {
  fn new(label: &str) -> Self {
    Self {
      bar: Mutex::new(ui::Progress::new(label.to_string())),
      outcome: Mutex::new(None),
      label: label.to_string(),
    }
  }

  fn callback(&self) -> impl Fn(InstallProgress) + '_ {
    move |event| {
      let Ok(mut bar) = self.bar.lock() else { return };
      match event {
        InstallProgress::Resolving => bar.tick("resolving the latest version"),
        InstallProgress::Downloading {
          bytes_downloaded,
          total_bytes,
        } => bar.set(bytes_downloaded, total_bytes),
        InstallProgress::Extracting => bar.tick("extracting"),
        InstallProgress::InstallingDeps { distro } => bar.tick(&format!("installing packages ({distro})")),
        InstallProgress::DepsInstalled => {
          if let Ok(mut outcome) = self.outcome.lock() {
            *outcome = Some(Outcome::Deps);
          }
        },
        InstallProgress::Complete { version, path } | InstallProgress::AlreadyInstalled { version, path } => {
          if let Ok(mut outcome) = self.outcome.lock() {
            *outcome = Some(Outcome::Browser { version, path });
          }
        },
      }
    }
  }

  /// Close the line as a failure, leaving whatever the bar had drawn erased
  /// so the error lands on a clean line.
  fn finish_failed(self) {
    if let Ok(bar) = self.bar.into_inner() {
      bar.finish_fail(&format!("{} failed", self.label));
    }
  }

  /// Close the line, and return the version and where it landed when
  /// this phase installed a browser.
  fn finish(self) -> Option<(String, String)> {
    let bar = self.bar.into_inner().ok()?;
    match self.outcome.into_inner().ok().flatten() {
      Some(Outcome::Deps) => {
        bar.finish_ok(&format!("{} installed", self.label));
        None
      },
      Some(Outcome::Browser { version, path }) => {
        bar.finish_ok(&format!(
          "{} {version} {}",
          self.label,
          ui::dim(&ui::short_path(std::path::Path::new(&path), 60))
        ));
        Some((version, path))
      },
      None => {
        bar.finish_quiet(&format!("{}: nothing to do", self.label));
        None
      },
    }
  }
}

/// What is installed for `browsers`, as Playwright has it: the browser that is meant where none is
/// named, and with a browser its edition for running without a window, so that a launch without one
/// has it.
fn expand_install_browsers(browsers: Vec<String>) -> Vec<String> {
  let browsers = if browsers.is_empty() {
    vec![Product::DEFAULT.name().to_owned()]
  } else {
    browsers
  };
  let mut expanded = Vec::new();
  for browser in &browsers {
    expanded.push(browser.clone());
    let headless = Product::named(browser).and_then(Product::headless_channel);
    let Some(release) = headless.and_then(|channel| channel.release.as_ref()) else {
      continue;
    };
    if !browsers.iter().any(|named| *named == release.target) {
      expanded.push(release.target.to_string());
    }
  }
  expanded
}

#[cfg(test)]
mod tests {
  use super::expand_install_browsers;

  #[test]
  fn default_and_chromium_install_include_headless_shell() {
    assert_eq!(
      expand_install_browsers(vec![]),
      vec!["chromium", "chromium-headless-shell"]
    );
    assert_eq!(
      expand_install_browsers(vec!["chromium".into()]),
      vec!["chromium", "chromium-headless-shell"]
    );
    assert_eq!(
      expand_install_browsers(vec!["chromium".into(), "chromium-headless-shell".into()]),
      vec!["chromium", "chromium-headless-shell"]
    );
    assert_eq!(
      expand_install_browsers(vec!["chromium-headless-shell".into()]),
      vec!["chromium-headless-shell"]
    );
    assert_eq!(expand_install_browsers(vec!["firefox".into()]), vec!["firefox"]);
  }
}
