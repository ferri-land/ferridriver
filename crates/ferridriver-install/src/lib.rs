//! Installing browsers, and finding them.
//!
//! What can be installed is a [`Release`]: those of the browsers are in
//! `ferridriver-product`, and one installer fetches them all into a cache of
//! ferridriver's own. Includes `--with-deps` support for installing
//! system-level dependencies on Linux (matching Playwright's nativeDeps).
//!
//! # Usage
//!
//! ```no_run
//! use ferridriver_install::{BrowserInstaller, locate};
//! use ferridriver_product::Product;
//!
//! # async fn example() -> ferridriver_error::Result<()> {
//! let installer = BrowserInstaller::new();
//! for release in Product::DEFAULT.releases() {
//!   installer.install(release, |_| {}).await?;
//! }
//! let program = locate(Product::DEFAULT, None, true)?;
//!
//! // The packages it needs on Linux, which takes sudo.
//! let family = Product::DEFAULT.description().family;
//! installer.install_system_deps(&[family], |_| {}).await?;
//! # Ok(())
//! # }
//! ```

mod android;
mod archive;
mod cache;
mod find;
mod host;
mod index;
mod ios;
#[cfg(any(target_os = "linux", test))]
mod linux;
mod playwright;
mod release;
#[cfg(test)]
mod tests;
#[cfg(target_os = "linux")]
mod webkit_libraries;

pub use android::{AndroidOptions, PreparedAndroidSdk};
pub use archive::ANDROID_DRIVER_APKS;
use archive::extract_zip;
#[cfg(test)]
use archive::{extract_tar_xz, link_stays_inside};
pub use cache::{INSTALLATION_COMPLETE, in_playwright_cache, in_playwright_s, playwright_cache_dir};
pub use ferridriver_product::Release;
pub use find::{channel_of, locate};
pub use playwright::FFMPEG;
use playwright::PW_CDN_MIRRORS;
#[cfg(test)]
use playwright::{PwBrowsersJson, browser_revision, browser_version};
pub use release::RemovedVersion;

use std::path::{Path, PathBuf};

use ferridriver_product::Family;
use ferridriver_product::products::{CHROMIUM, chromium};
use futures::StreamExt;
use reqwest::Client;
use tokio::io::AsyncWriteExt;

use ferridriver_error::{FerriError, Result};

fn backend_err(context: impl std::fmt::Display) -> FerriError {
  FerriError::backend(context.to_string())
}

async fn install_lock(path: &Path) -> Result<std::fs::File> {
  let lock = std::fs::OpenOptions::new()
    .create(true)
    .truncate(false)
    .write(true)
    .open(path)?;
  let deadline = tokio::time::Instant::now() + std::time::Duration::from_mins(30);
  loop {
    match lock.try_lock() {
      Ok(()) => return Ok(lock),
      Err(std::fs::TryLockError::WouldBlock) if tokio::time::Instant::now() < deadline => {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
      },
      Err(error) => return Err(backend_err(format!("locking device dependencies: {error}"))),
    }
  }
}

/// Lowercase hex SHA-256, for pinning a downloaded artifact to its
/// published bytes.
fn sha256_hex(bytes: &[u8]) -> String {
  use sha2::Digest;
  hex(&sha2::Sha256::digest(bytes))
}

/// [`sha256_hex`] of what is in `file`.
fn sha256_of(file: &Path) -> std::io::Result<String> {
  use sha2::Digest;
  use std::io::Read as _;
  let mut hasher = sha2::Sha256::new();
  let mut file = std::fs::File::open(file)?;
  let mut chunk = vec![0; 1 << 20];
  loop {
    let read = file.read(&mut chunk)?;
    if read == 0 {
      return Ok(hex(&hasher.finalize()));
    }
    hasher.update(&chunk[..read]);
  }
}

fn hex(digest: &[u8]) -> String {
  digest.iter().fold(String::with_capacity(64), |mut out, byte| {
    use std::fmt::Write as _;
    let _ = write!(out, "{byte:02x}");
    out
  })
}

/// axe-core, the accessibility rule engine.
///
/// Pinned to the version Lighthouse bundles rather than to the latest
/// release: the two are compared against each other, and a rule that
/// only one of them has would read as a disagreement about the page.
const AXE_CORE_VERSION: &str = "4.14.1";

/// Published tarball contents are immutable per version, so the digest
/// pins the bytes as well as the number. A mismatch means the artifact
/// changed under a fixed version, which is not a thing to shrug at.
const AXE_CORE_SHA256: &str = "29348999450cdf2849a8e70b7912fc2da85a849da39c0d0d5394f51d4a9ed95c";

/// Download retry count (matches Playwright's 5 attempts).
const DOWNLOAD_RETRIES: u32 = 5;

// ---------------------------------------------------------------------------
// Progress reporting
// ---------------------------------------------------------------------------

/// Progress updates during browser installation.
#[derive(Debug, Clone)]
pub enum InstallProgress {
  /// Finding out which build is the newest.
  Resolving,
  /// Downloading the browser archive.
  Downloading {
    bytes_downloaded: u64,
    total_bytes: Option<u64>,
  },
  /// Extracting the archive to disk.
  Extracting,
  /// Installation complete.
  Complete { version: String, path: String },
  /// Browser already installed, skipping download.
  AlreadyInstalled { version: String, path: String },
  /// Installing system dependencies.
  InstallingDeps { distro: String },
  /// System dependencies installed.
  DepsInstalled,
}

// ---------------------------------------------------------------------------
// Installer
// ---------------------------------------------------------------------------

/// What installs browsers into one cache.
pub struct BrowserInstaller {
  cache_dir: PathBuf,
  /// What this machine is called where builds are published.
  host: Vec<String>,
  client: std::sync::OnceLock<Client>,
  download_hosts: Vec<String>,
}

impl BrowserInstaller {
  /// Create a new installer with the default cache directory.
  ///
  /// Cache locations:
  /// - Linux: `~/.cache/ferridriver/`
  /// - macOS: `~/Library/Caches/ferridriver/`
  /// - Windows: `%LOCALAPPDATA%/ferridriver/`
  ///
  /// Override with `FERRIDRIVER_BROWSERS_PATH` env var.
  #[must_use]
  pub fn new() -> Self {
    Self::with_cache_dir(default_cache_dir())
  }

  /// Create an installer with a custom cache directory.
  #[must_use]
  pub fn with_cache_dir(cache_dir: PathBuf) -> Self {
    Self {
      cache_dir,
      host: host::names(),
      client: std::sync::OnceLock::new(),
      download_hosts: PW_CDN_MIRRORS.iter().map(|host| (*host).to_string()).collect(),
    }
  }

  /// Download Playwright's builds from `hosts`, tried in order, instead of
  /// Playwright's CDN mirrors. What `PLAYWRIGHT_DOWNLOAD_HOST` does for
  /// Playwright: a mirror inside a network that cannot reach the CDN, or a
  /// local server under test. Each host serves `builds/<browser>/<revision>/<archive>`.
  #[must_use]
  pub fn with_download_hosts(mut self, hosts: Vec<String>) -> Self {
    self.download_hosts = hosts;
    self
  }

  /// The HTTP client, built on first use. Building it loads the system's CA
  /// certificates, which a bare image only gains from
  /// [`Self::install_system_deps`], so it waits until a download needs it.
  fn client(&self) -> Result<&Client> {
    if let Some(client) = self.client.get() {
      return Ok(client);
    }
    let built = Client::builder()
      .user_agent(concat!("ferridriver/", env!("CARGO_PKG_VERSION")))
      .build()
      .map_err(|e| backend_err(format!("no HTTP client for downloads: {e}")))?;
    Ok(self.client.get_or_init(|| built))
  }

  /// Return the cache directory path.
  #[must_use]
  pub fn cache_dir(&self) -> &Path {
    &self.cache_dir
  }

  /// Where axe-core lives once installed.
  ///
  /// Alongside the browsers rather than inside the binary: it is a
  /// third-party artifact under a different licence to this repository,
  /// and it is fetched the same way and to the same place as every
  /// other third-party artifact ferridriver needs.
  #[must_use]
  pub fn axe_core_path(&self) -> PathBuf {
    self
      .cache_dir
      .join(format!("axe-core-{AXE_CORE_VERSION}"))
      .join("axe.min.js")
  }

  /// Install axe-core, the engine behind every accessibility check.
  ///
  /// Returns the path to the script. Already-installed is decided by
  /// the digest and not by the file merely existing, so a truncated
  /// download is re-fetched rather than injected into a page.
  ///
  /// # Errors
  ///
  /// Returns an error if the download fails after all retries, or if
  /// what arrived does not match `AXE_CORE_SHA256`.
  pub async fn install_axe_core<F>(&self, progress: F) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    let dest = self.axe_core_path();
    let display = dest.display().to_string();
    if let Ok(existing) = tokio::fs::read(&dest).await
      && sha256_hex(&existing) == AXE_CORE_SHA256
    {
      progress(InstallProgress::AlreadyInstalled {
        version: AXE_CORE_VERSION.to_string(),
        path: display.clone(),
      });
      return Ok(display);
    }

    progress(InstallProgress::Resolving);
    if let Some(parent) = dest.parent() {
      tokio::fs::create_dir_all(parent).await?;
    }
    let url = format!("https://cdn.jsdelivr.net/npm/axe-core@{AXE_CORE_VERSION}/axe.min.js");

    let mut last: Option<FerriError> = None;
    for _ in 0..DOWNLOAD_RETRIES {
      match self.download_file(&url, &dest, &progress).await {
        Ok(()) => {
          let bytes = tokio::fs::read(&dest).await?;
          let digest = sha256_hex(&bytes);
          if digest == AXE_CORE_SHA256 {
            progress(InstallProgress::Complete {
              version: AXE_CORE_VERSION.to_string(),
              path: display.clone(),
            });
            return Ok(display);
          }
          let _ = tokio::fs::remove_file(&dest).await;
          last = Some(backend_err(format!(
            "axe-core {AXE_CORE_VERSION} digest mismatch: expected {AXE_CORE_SHA256}, got {digest}"
          )));
        },
        Err(e) => last = Some(e),
      }
    }
    Err(last.unwrap_or_else(|| backend_err("axe-core download failed")))
  }

  /// Download a file with streaming progress.
  async fn download_file<F>(&self, url: &str, dest: &Path, progress: &F) -> Result<()>
  where
    F: Fn(InstallProgress),
  {
    let response = self
      .client()?
      .get(url)
      .send()
      .await
      .map_err(|e| backend_err(format!("request failed: {e}")))?;

    if !response.status().is_success() {
      return Err(backend_err(format!("HTTP {}: {url}", response.status())));
    }

    let total_bytes = response.content_length();
    let mut bytes_downloaded: u64 = 0;

    let mut file = tokio::fs::File::create(dest).await?;

    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
      let chunk = chunk.map_err(|e| backend_err(format!("download error: {e}")))?;
      file.write_all(&chunk).await?;
      bytes_downloaded += chunk.len() as u64;
      progress(InstallProgress::Downloading {
        bytes_downloaded,
        total_bytes,
      });
    }
    file.flush().await?;

    Ok(())
  }

  /// Install the system packages that browsers of `families` need on Linux, plus the
  /// virtual display and fonts every browser uses.
  ///
  /// Detects the distribution from `/etc/os-release` and installs with
  /// `apt-get` or `pacman`, through `sudo` unless already root. The same as
  /// `npx playwright install-deps <browsers>`. Other platforms need nothing.
  ///
  /// # Errors
  ///
  /// Returns an error if there is no package list for this distribution or
  /// the package manager fails.
  #[cfg(target_os = "linux")]
  pub async fn install_system_deps<F>(&self, families: &[Family], progress: F) -> Result<()>
  where
    F: Fn(InstallProgress),
  {
    let platform = linux::host_platform(&host::os_release(), std::env::consts::ARCH);
    let (manager, packages) = linux::packages(&platform, families)?;

    progress(InstallProgress::InstallingDeps {
      distro: platform.clone(),
    });

    let (tool, commands) = match manager {
      linux::PackageManager::Apt => (
        "apt-get",
        format!(
          "apt-get update && apt-get install -y --no-install-recommends {}",
          packages.join(" ")
        ),
      ),
      linux::PackageManager::Pacman => (
        "pacman",
        format!("pacman -Sy --noconfirm --needed {}", packages.join(" ")),
      ),
    };

    let (cmd, args) = if rustix::process::getuid().is_root() {
      ("sh".to_string(), vec!["-c".to_string(), commands])
    } else {
      (
        "sudo".to_string(),
        vec!["--".to_string(), "sh".to_string(), "-c".to_string(), commands],
      )
    };

    let status = tokio::process::Command::new(&cmd)
      .args(&args)
      .stdin(std::process::Stdio::inherit())
      .stdout(std::process::Stdio::inherit())
      .stderr(std::process::Stdio::inherit())
      .status()
      .await?;

    if !status.success() {
      return Err(backend_err(format!(
        "{tool} exited with code: {}",
        status.code().unwrap_or(-1)
      )));
    }

    progress(InstallProgress::DepsInstalled);
    Ok(())
  }

  /// No system dependencies are required on this platform.
  #[cfg(not(target_os = "linux"))]
  pub fn install_system_deps<F>(
    &self,
    families: &[Family],
    progress: F,
  ) -> impl std::future::Future<Output = Result<()>>
  where
    F: Fn(InstallProgress),
  {
    futures::FutureExt::map(std::future::ready((self, families, progress)), |_| Ok(()))
  }

  /// Install the `ChromeDriver` built for the newest Chromium in the cache,
  /// from the Chrome for Testing CDN, and answer its path. A driver only
  /// starts the browser of its own version, so it follows the installed
  /// Chromium rather than the latest stable release; installing that
  /// Chromium first is what `chromium chromedriver` in one command does.
  /// Installs to `{cache}/chromedriver-{version}/`.
  ///
  /// # Errors
  ///
  /// Fails when no Chromium is installed, the download fails after all
  /// retries, or extraction leaves no executable.
  pub async fn install_chromedriver<F>(&self, progress: F) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    progress(InstallProgress::Resolving);
    let version = self.installed_chromium_version().ok_or_else(|| {
      FerriError::invalid_argument(
        "chromedriver",
        "no Chromium is installed to pair it with: run `ferridriver install chromium chromedriver`",
      )
    })?;
    self.install_exactly(&chromium::DRIVER, version, &progress).await
  }

  /// The version of the newest Chromium installed in the cache.
  fn installed_chromium_version(&self) -> Option<String> {
    let chromium = CHROMIUM.description().release.as_ref()?;
    cache::in_ours(&self.cache_dir, chromium).map(|(version, _)| version)
  }

  /// The `ChromeDriver` installed for the newest installed Chromium, if
  /// there is one.
  #[must_use]
  pub fn find_installed_chromedriver(&self) -> Option<String> {
    let of_chromium = self.installed_chromium_version()?;
    let dir = self.cache_dir.join(format!("{}{of_chromium}", chromium::DRIVER.dir));
    let is_whole = dir.join(cache::DOWNLOADED).is_file();
    let driver = cache::program_in(&dir, &chromium::DRIVER).filter(|_| is_whole)?;
    Some(driver.to_string_lossy().into_owned())
  }
}

/// ferridriver's own browser cache: `FERRIDRIVER_BROWSERS_PATH`, or
/// `ferridriver` under the platform cache directory.
#[must_use]
pub fn default_cache_dir() -> PathBuf {
  std::env::var_os("FERRIDRIVER_BROWSERS_PATH").map_or_else(
    || {
      dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("ferridriver")
    },
    PathBuf::from,
  )
}

impl Default for BrowserInstaller {
  fn default() -> Self {
    Self::new()
  }
}

/// The answer to `request`, asked for again when the server or the network is
/// having trouble: a release cannot be looked up without it.
pub(crate) async fn answer(request: reqwest::RequestBuilder) -> reqwest::Result<reqwest::Response> {
  answer_with(request, &[500, 2000, 5000]).await
}

/// [`answer`], asking again after each of `pauses`, in milliseconds.
async fn answer_with(mut request: reqwest::RequestBuilder, pauses: &[u64]) -> reqwest::Result<reqwest::Response> {
  let in_trouble = |error: &reqwest::Error| match error.status() {
    Some(status) => status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS,
    None => error.is_connect() || error.is_timeout(),
  };
  for pause in pauses {
    let again = request.try_clone();
    let answered = request.send().await.and_then(reqwest::Response::error_for_status);
    match (answered, again) {
      (Err(error), Some(again)) if in_trouble(&error) => {
        tracing::debug!(%error, "asking again");
        tokio::time::sleep(std::time::Duration::from_millis(*pause)).await;
        request = again;
      },
      (answered, _) => return answered,
    }
  }
  request.send().await?.error_for_status()
}
