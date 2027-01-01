//! What Playwright publishes: the list of its builds, the servers that have
//! them, and of those the two that are no browsers.

use std::borrow::Cow::Borrowed;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use ferridriver_error::Result;
use ferridriver_product::{Release, Source, build};

use crate::archive::{ANDROID_DRIVER_APKS, extract_zip};
use crate::cache::version_order;
use crate::{BrowserInstaller, InstallProgress, backend_err};

/// The ffmpeg that video recording encodes with. It decodes the
/// screencast's JPEG frames and writes VP8 into `WebM`, and nothing else.
pub static FFMPEG: Release = Release {
  title: Borrowed("ffmpeg"),
  target: Borrowed("ffmpeg"),
  dir: Borrowed("ffmpeg-"),
  dir_of_playwright: Some(Borrowed("ffmpeg-")),
  pinned: None,
  source: Source::Playwright {
    name: Borrowed("ffmpeg"),
  },
  builds: Borrowed(&[
    build("ubuntu22.04-x64", "ffmpeg-linux.zip", "ffmpeg-linux"),
    build("ubuntu22.04-arm64", "ffmpeg-linux-arm64.zip", "ffmpeg-linux"),
    build("ubuntu24.04-x64", "ffmpeg-linux.zip", "ffmpeg-linux"),
    build("ubuntu24.04-arm64", "ffmpeg-linux-arm64.zip", "ffmpeg-linux"),
    build("ubuntu26.04-x64", "ffmpeg-linux.zip", "ffmpeg-linux"),
    build("ubuntu26.04-arm64", "ffmpeg-linux-arm64.zip", "ffmpeg-linux"),
    build("arch-x64", "ffmpeg-linux.zip", "ffmpeg-linux"),
    build("arch-arm64", "ffmpeg-linux-arm64.zip", "ffmpeg-linux"),
    build("debian12-x64", "ffmpeg-linux.zip", "ffmpeg-linux"),
    build("debian12-arm64", "ffmpeg-linux-arm64.zip", "ffmpeg-linux"),
    build("debian13-x64", "ffmpeg-linux.zip", "ffmpeg-linux"),
    build("debian13-arm64", "ffmpeg-linux-arm64.zip", "ffmpeg-linux"),
    build("mac14", "ffmpeg-mac.zip", "ffmpeg-mac"),
    build("mac14-arm64", "ffmpeg-mac-arm64.zip", "ffmpeg-mac"),
    build("mac15", "ffmpeg-mac.zip", "ffmpeg-mac"),
    build("mac15-arm64", "ffmpeg-mac-arm64.zip", "ffmpeg-mac"),
    build("mac26", "ffmpeg-mac.zip", "ffmpeg-mac"),
    build("mac26-arm64", "ffmpeg-mac-arm64.zip", "ffmpeg-mac"),
    build("win-x64", "ffmpeg-win64.zip", "ffmpeg-win64.exe"),
  ]),
  former_programs: Borrowed(&[]),
  elsewhere: None,
};

/// The browsers Playwright's main branch is on: the newest builds it has,
/// which its next release will ship.
const PW_BROWSERS_URL: &str =
  "https://raw.githubusercontent.com/microsoft/playwright/main/packages/playwright-core/browsers.json";

/// The version `browsers` names for `name`, as the browser itself has it.
pub(crate) fn browser_version(browsers: PwBrowsersJson, name: &str) -> Result<String> {
  browsers
    .browsers
    .into_iter()
    .find(|b| b.name == name)
    .and_then(|b| b.browser_version)
    .ok_or_else(|| backend_err(format!("Playwright browsers.json names no version of {name}")))
}

/// The build revision `browsers` names for `name`, taking the override
/// for `platform` when there is one.
pub(crate) fn browser_revision(browsers: PwBrowsersJson, name: &str, platform: &str) -> Result<String> {
  browsers
    .browsers
    .into_iter()
    .find(|b| b.name == name)
    .map(|mut b| b.revision_overrides.remove(platform).unwrap_or(b.revision))
    .ok_or_else(|| backend_err(format!("Playwright browsers.json missing {name} entry")))
}

/// Playwright CDN mirrors. Try in order; on connection failure, fall over.
pub(crate) const PW_CDN_MIRRORS: &[&str] = &[
  "https://cdn.playwright.dev/dbazure/download/playwright",
  "https://playwright.download.prss.microsoft.com/dbazure/download/playwright",
  "https://cdn.playwright.dev",
];

#[derive(Debug, Deserialize)]
pub(crate) struct PwBrowsersJson {
  pub(crate) browsers: Vec<PwBrowserEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PwBrowserEntry {
  pub(crate) name: String,
  pub(crate) revision: String,
  #[serde(default)]
  pub(crate) browser_version: Option<String>,
  /// Host platforms pinned to an older build, such as `mac14-arm64`.
  #[serde(default)]
  pub(crate) revision_overrides: std::collections::BTreeMap<String, String>,
}

impl BrowserInstaller {
  pub(crate) async fn playwright_browsers(&self) -> Result<PwBrowsersJson> {
    crate::answer(self.client()?.get(PW_BROWSERS_URL))
      .await
      .map_err(|e| backend_err(format!("failed to fetch Playwright's browsers.json: {e}")))?
      .json()
      .await
      .map_err(|e| backend_err(format!("failed to parse Playwright's browsers.json: {e}")))
  }

  /// Download Playwright's Android driver: the two APKs `_android` installs
  /// on a device for its selector actions and its `input`. The same
  /// archive, from the same mirrors, that `playwright install android`
  /// fetches.
  ///
  /// # Errors
  ///
  /// Returns an error if the registry or every mirror is unreachable, or
  /// the archive does not hold both APKs.
  pub async fn install_android_driver<F>(&self, progress: F) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    progress(InstallProgress::Resolving);
    let browsers = self.playwright_browsers().await?;
    let revision = browser_revision(browsers, "android", "")?;

    let install_dir = self.cache_dir.join(format!("android-driver-{revision}"));
    let marker_file = install_dir.join(".downloaded");
    let complete = |dir: &Path| ANDROID_DRIVER_APKS.iter().all(|apk| dir.join(apk).exists());
    if marker_file.exists() && complete(&install_dir) {
      let path = install_dir.to_string_lossy().to_string();
      progress(InstallProgress::AlreadyInstalled {
        version: revision,
        path: path.clone(),
      });
      return Ok(path);
    }
    if install_dir.exists() {
      let _ = tokio::fs::remove_dir_all(&install_dir).await;
    }

    let tmp_dir = self.cache_dir.join(".tmp");
    tokio::fs::create_dir_all(&tmp_dir).await?;
    let zip_path = tmp_dir.join(format!("android-driver-{revision}.zip"));
    let urls = self.on_hosts(&format!("builds/android/{revision}/android.zip"))?;
    self
      .download(&urls, &zip_path, None, "Android driver", &progress)
      .await?;

    progress(InstallProgress::Extracting);
    tokio::fs::create_dir_all(&install_dir).await?;
    let install_dir_clone = install_dir.clone();
    let zip_path_clone = zip_path.clone();
    tokio::task::spawn_blocking(move || extract_zip(&zip_path_clone, &install_dir_clone))
      .await
      .map_err(|e| backend_err(format!("extract task failed: {e}")))??;
    let _ = tokio::fs::remove_file(&zip_path).await;
    if !complete(&install_dir) {
      return Err(backend_err(format!(
        "extraction completed but the driver APKs are not in {}",
        install_dir.display()
      )));
    }
    let _ = tokio::fs::write(&marker_file, revision.as_bytes()).await;

    let path = install_dir.to_string_lossy().to_string();
    progress(InstallProgress::Complete {
      version: revision,
      path: path.clone(),
    });
    Ok(path)
  }

  /// The directory of an installed Android driver, the newest when there
  /// are several, or `None` when [`Self::install_android_driver`] has not
  /// run.
  #[must_use]
  pub fn find_installed_android_driver(&self) -> Option<PathBuf> {
    let entries = std::fs::read_dir(&self.cache_dir).ok()?;
    let mut candidates: Vec<_> = entries
      .filter_map(std::result::Result::ok)
      .filter(|e| e.file_name().to_string_lossy().starts_with("android-driver-"))
      .collect();
    candidates.sort_by_key(|entry| std::cmp::Reverse(version_order(&entry.file_name().to_string_lossy())));
    candidates
      .into_iter()
      .map(|entry| entry.path())
      .find(|dir| dir.join(".downloaded").exists() && ANDROID_DRIVER_APKS.iter().all(|apk| dir.join(apk).exists()))
  }
}
