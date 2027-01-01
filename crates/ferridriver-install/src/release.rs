//! Browsers that are one executable per platform on the GitHub releases of
//! their project, each asset with the SHA-256 that GitHub computed.

use super::{BrowserInstaller, CacheFamily, InstallProgress, backend_err};
use ferridriver_error::{FerriError, Result};

/// How such a browser is released.
struct Build {
  product: &'static str,
  /// `owner/name` on GitHub.
  repository: &'static str,
  family: CacheFamily,
  /// The name of the executable once it is installed.
  executable: &'static str,
  /// The asset for this machine, where there is one.
  asset: Option<String>,
  /// Where the asset is compressed with gzip.
  is_gzipped: bool,
  /// What to do on a machine that has no build.
  elsewhere: &'static str,
}

fn lightpanda() -> Build {
  let os = match std::env::consts::OS {
    os @ ("macos" | "linux") => Some(os),
    _ => None,
  };
  Build {
    product: "Lightpanda",
    repository: "lightpanda-io/browser",
    family: CacheFamily::Lightpanda,
    executable: "lightpanda",
    asset: os.map(|os| format!("lightpanda-{}-{os}", std::env::consts::ARCH)),
    is_gzipped: false,
    elsewhere: "run it in WSL on Windows",
  }
}

fn blood_browser() -> Build {
  // The one for Windows is a command line without a server to drive.
  let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
    ("macos", "aarch64") => Some("macos-arm64"),
    ("linux", "aarch64") => Some("linux-arm64"),
    ("linux", "x86_64") => Some("linux-x64"),
    _ => None,
  };
  Build {
    product: "blood-browser",
    repository: "context-dot-dev/blood-browser",
    family: CacheFamily::BloodBrowser,
    executable: "blood-browser",
    asset: platform.map(|platform| format!("blood-browser-{platform}.gz")),
    is_gzipped: true,
    elsewhere: "run it in WSL on Windows, and in Docker on an Intel Mac",
  }
}

#[derive(serde::Deserialize)]
struct Release {
  tag_name: String,
  assets: Vec<Asset>,
}

#[derive(serde::Deserialize)]
struct Asset {
  name: String,
  browser_download_url: String,
  #[serde(default)]
  digest: Option<String>,
}

impl BrowserInstaller {
  /// Install the newest Lightpanda release into the cache.
  ///
  /// # Errors
  ///
  /// Returns an error when the release cannot be resolved, the host has
  /// no published build (Windows runs it through WSL), or the download
  /// fails or does not match the SHA-256 GitHub lists for it.
  pub async fn install_lightpanda<F>(&self, progress: F) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    self.install_github_build(&lightpanda(), progress).await
  }

  /// Install the newest blood-browser release into the cache.
  ///
  /// # Errors
  ///
  /// As [`Self::install_lightpanda`]. There is no build that can be driven
  /// for Windows or for a Mac with an Intel processor.
  pub async fn install_blood_browser<F>(&self, progress: F) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    self.install_github_build(&blood_browser(), progress).await
  }

  /// The newest Lightpanda `ferridriver install lightpanda` put in the cache.
  #[must_use]
  pub fn find_installed_lightpanda(&self) -> Option<String> {
    self.find_github_build(&lightpanda())
  }

  /// The newest blood-browser `ferridriver install blood-browser` put in the cache.
  #[must_use]
  pub fn find_installed_blood_browser(&self) -> Option<String> {
    self.find_github_build(&blood_browser())
  }

  fn find_github_build(&self, build: &Build) -> Option<String> {
    let entries = std::fs::read_dir(&self.cache_dir).ok()?;
    let mut candidates: Vec<_> = entries
      .filter_map(std::result::Result::ok)
      .filter(|entry| build.family.version_of(&entry.file_name().to_string_lossy()).is_some())
      .collect();
    candidates.sort_by_key(|entry| std::cmp::Reverse(super::version_order(&entry.file_name().to_string_lossy())));
    candidates.into_iter().find_map(|entry| {
      let executable = entry.path().join(build.executable);
      (entry.path().join(".downloaded").exists() && executable.is_file())
        .then(|| executable.to_string_lossy().into_owned())
    })
  }

  async fn install_github_build<F>(&self, build: &Build, progress: F) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    let Build {
      product, repository, ..
    } = *build;
    let Some(asset_name) = &build.asset else {
      return Err(FerriError::unavailable(format!(
        "{product} publishes no build for {} on {}; {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        build.elsewhere
      )));
    };
    progress(InstallProgress::Resolving);
    let mut request = self
      .client()?
      .get(format!("https://api.github.com/repos/{repository}/releases/latest"))
      .header(reqwest::header::ACCEPT, "application/vnd.github+json");
    // Unauthenticated API calls share a small hourly limit per address,
    // which a CI fleet behind one NAT runs through.
    if let Ok(token) = std::env::var("GITHUB_TOKEN")
      && !token.is_empty()
    {
      request = request.bearer_auth(token);
    }
    let release: Release = crate::answer(request)
      .await
      .map_err(|e| backend_err(format!("failed to resolve the latest {product} release: {e}")))?
      .json()
      .await
      .map_err(|e| backend_err(format!("failed to parse the latest {product} release: {e}")))?;
    let version = release.tag_name;
    let asset = release
      .assets
      .into_iter()
      .find(|asset| &asset.name == asset_name)
      .ok_or_else(|| FerriError::unavailable(format!("{product} {version} has no {asset_name} build")))?;
    let sha256 = asset
      .digest
      .as_deref()
      .and_then(|digest| digest.strip_prefix("sha256:"))
      .ok_or_else(|| backend_err(format!("GitHub lists no SHA-256 for {asset_name}")))?
      .to_owned();

    let install_dir = self.cache_dir.join(format!("{}{version}", build.family.prefix()));
    let marker = install_dir.join(".downloaded");
    let executable = install_dir.join(build.executable);
    let path = executable.to_string_lossy().into_owned();
    if marker.exists() && executable.is_file() {
      progress(InstallProgress::AlreadyInstalled {
        version,
        path: path.clone(),
      });
      return Ok(path);
    }
    if install_dir.exists() {
      tokio::fs::remove_dir_all(&install_dir).await?;
    }
    tokio::fs::create_dir_all(&install_dir).await?;
    let downloaded = install_dir.join(asset_name);
    self
      .download_verified(&asset.browser_download_url, &downloaded, &sha256, product, &progress)
      .await?;
    if build.is_gzipped {
      let (from, to) = (downloaded.clone(), executable.clone());
      tokio::task::spawn_blocking(move || gunzip(&from, &to))
        .await
        .map_err(|e| backend_err(format!("unpacking task failed: {e}")))??;
      tokio::fs::remove_file(&downloaded).await?;
    } else {
      tokio::fs::rename(&downloaded, &executable).await?;
    }
    #[cfg(unix)]
    {
      use std::os::unix::fs::PermissionsExt;
      std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755))?;
    }
    tokio::fs::write(&marker, version.as_bytes()).await?;
    progress(InstallProgress::Complete {
      version,
      path: path.clone(),
    });
    Ok(path)
  }
}

fn gunzip(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
  let mut packed = flate2::read::GzDecoder::new(std::fs::File::open(from)?);
  std::io::copy(&mut packed, &mut std::fs::File::create(to)?).map(|_| ())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn finds_the_newest_build_that_was_downloaded_whole() {
    let cache = tempfile::tempdir().unwrap();
    let installer = BrowserInstaller::with_cache_dir(cache.path().to_path_buf());
    for (version, is_whole) in [("v0.1.9", true), ("v0.1.10", true), ("v0.2.0", false)] {
      let dir = cache.path().join(format!("blood-browser-{version}"));
      std::fs::create_dir(&dir).unwrap();
      std::fs::write(dir.join("blood-browser"), "").unwrap();
      if is_whole {
        std::fs::write(dir.join(".downloaded"), version).unwrap();
      }
    }
    let found = installer.find_installed_blood_browser().unwrap();
    assert!(found.contains("blood-browser-v0.1.10"), "{found}");
    assert_eq!(installer.find_installed_lightpanda(), None);
  }

  #[test]
  fn unpacks_a_gzipped_executable() {
    use std::io::Write as _;
    let dir = tempfile::tempdir().unwrap();
    let (packed, unpacked) = (dir.path().join("a.gz"), dir.path().join("a"));
    let mut encoder =
      flate2::write::GzEncoder::new(std::fs::File::create(&packed).unwrap(), flate2::Compression::fast());
    encoder.write_all(b"an executable").unwrap();
    encoder.finish().unwrap();
    gunzip(&packed, &unpacked).unwrap();
    assert_eq!(std::fs::read(unpacked).unwrap(), b"an executable");
  }
}
