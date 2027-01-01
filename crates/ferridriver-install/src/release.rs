//! Installing a build of a [`Release`], wherever it is published.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use ferridriver_error::{FerriError, Result};
use ferridriver_product::{Build, Newest, Release, Source};

use crate::cache::{DOWNLOADED, INSTALLATION_COMPLETE, in_ours, program_in, version_order};
use crate::host::build_for;
use crate::index::Listed;
use crate::{BrowserInstaller, DOWNLOAD_RETRIES, InstallProgress, archive, backend_err, playwright};

/// A version that `install` cleared out of the cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovedVersion {
  pub version: String,
  pub path: PathBuf,
}

/// Where the asset of a version is.
enum Origin {
  /// Below each of the download hosts of Playwright.
  Playwright(String),
  Url(String),
  Checked {
    url: String,
    sha256: String,
  },
  Index(Box<Listed>),
}

/// How a directory says that all of a build is in it.
struct Marker {
  name: &'static str,
  holds: String,
  /// Whether one that holds something else is of another build. Playwright gives the builds for
  /// two releases of a system one number.
  is_exact: bool,
}

impl Marker {
  async fn is_in(&self, dir: &Path) -> bool {
    let held = tokio::fs::read_to_string(dir.join(self.name)).await;
    held.is_ok_and(|held| !self.is_exact || held == self.holds)
  }
}

#[derive(serde::Deserialize)]
struct OnGitHub {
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
  /// Install the newest build of `release` for this machine into the cache, or the one that it is
  /// pinned to, and answer the path of its program.
  ///
  /// # Errors
  ///
  /// Returns an error when there is no build for this machine, its source cannot be reached, the
  /// download fails after all retries or has another SHA-256 than its source lists, or unpacking
  /// fails.
  pub async fn install<F>(&self, release: &Release, progress: F) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    let build = self.build_here(release)?;
    if let Source::System { version } = &release.source {
      return in_the_system(release, version, build, &progress).await;
    }
    let (version, from) = if let (Some(pinned), Source::Playwright { name }) = (&release.pinned, &release.source) {
      (pinned.to_string(), on_playwright(name, pinned, &build.asset))
    } else {
      progress(InstallProgress::Resolving);
      self.newest(release, build).await?
    };
    self.install_version(release, build, version, from, &progress).await
  }

  /// Install the build of `release` with this `version` into the cache. Its source has to be one
  /// whose addresses follow from the version.
  ///
  /// # Errors
  ///
  /// As [`Self::install`].
  pub(crate) async fn install_exactly<F>(&self, release: &Release, version: String, progress: &F) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    let build = self.build_here(release)?;
    let from = match &release.source {
      Source::Playwright { name } => on_playwright(name, &version, &build.asset),
      Source::Url { address, .. } => Origin::Url(address_of(address, &build.asset, &version)),
      Source::GitHub { .. } | Source::Index { .. } | Source::System { .. } => {
        return Err(FerriError::unavailable(format!(
          "{} publishes only its newest version",
          release.title
        )));
      },
    };
    self.install_version(release, build, version, from, progress).await
  }

  /// Install build `revision` of `release`, one that Playwright makes, into Playwright's browser
  /// cache at `cache`, laid out as `playwright install` lays it out and marked complete by
  /// `INSTALLATION_COMPLETE`. Playwright, and a launch that finds nothing in our own cache, both
  /// find a build installed this way.
  ///
  /// For a project pinned to one `playwright-core`, whose `browsers.json`
  /// names the revision. [`Self::install`] instead installs the
  /// newest build into ferridriver's own cache. A build already
  /// marked complete is kept, and a directory left without the marker by an
  /// interrupted install is replaced.
  ///
  /// # Errors
  ///
  /// Returns an error if `revision` is not a build number, Playwright makes no such build for this
  /// machine, the download fails from every host after all retries, or extraction fails.
  pub async fn install_revision<F>(
    &self,
    release: &Release,
    revision: &str,
    cache: &Path,
    progress: F,
  ) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    let (Source::Playwright { name }, Some(prefix)) = (&release.source, &release.dir_of_playwright) else {
      return Err(FerriError::unavailable(format!(
        "{} is no build of Playwright's",
        release.title
      )));
    };
    if revision.is_empty() || !revision.bytes().all(|byte| byte.is_ascii_digit()) {
      return Err(FerriError::invalid_argument(
        "revision",
        format!("'{revision}' is not a {} build number", release.title),
      ));
    }
    let build = self.build_here(release)?;
    let marker = Marker {
      name: INSTALLATION_COMPLETE,
      holds: String::new(),
      is_exact: false,
    };
    self
      .put(
        release,
        build,
        &cache.join(format!("{prefix}{revision}")),
        &marker,
        revision,
        on_playwright(name, revision, &build.asset),
        &progress,
      )
      .await
  }

  /// The program of the newest build of `release` in our cache, or of the one it is pinned to.
  #[must_use]
  pub fn installed(&self, release: &Release) -> Option<PathBuf> {
    in_ours(&self.cache_dir, release).map(|(_, program)| program)
  }

  /// Remove the versions of `release` that `kept` replaced: the ones
  /// that sort before it. Playwright's `install` removes the browsers no
  /// installation refers to any more (`--no-remove` keeps them); here a
  /// launch takes the newest version in the cache, so an older one is
  /// what nothing will run again. A version newer than `kept` is what a
  /// launch would pick, and is left alone. So is every version of a pinned
  /// release: another ferridriver is pinned to another one.
  ///
  /// Only directories of this release are touched; a symlink is not
  /// followed or removed, and a version that is running stays: a browser
  /// reads its files for as long as it runs.
  ///
  /// # Errors
  ///
  /// Returns an error if a version that should go cannot be removed.
  pub async fn remove_older_versions(&self, release: &Release, kept: &str) -> Result<Vec<RemovedVersion>> {
    let root = self.root_of(release);
    if release.pinned.is_some() {
      return Ok(Vec::new());
    }
    let Ok(entries) = std::fs::read_dir(&root) else {
      return Ok(Vec::new());
    };
    let kept_order = version_order(kept);
    let mut removed = Vec::new();
    for entry in entries.filter_map(std::result::Result::ok) {
      let name = entry.file_name().to_string_lossy().into_owned();
      let Some(version) = release.version_in(&name) else {
        continue;
      };
      let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
      if !is_dir || version == kept || version_order(version) >= kept_order {
        continue;
      }
      let path = entry.path();
      if is_running_from(&path).await {
        tracing::info!("{} is in use and stays", path.display());
        continue;
      }
      tokio::fs::remove_dir_all(&path)
        .await
        .map_err(|e| backend_err(format!("could not remove {}: {e}", path.display())))?;
      removed.push(RemovedVersion {
        version: version.to_string(),
        path,
      });
    }
    removed.sort_by_key(|gone| version_order(&gone.version));
    Ok(removed)
  }

  fn build_here<'a>(&self, release: &'a Release) -> Result<&'a Build> {
    build_for(release, &self.host).ok_or_else(|| {
      let on = self.host.join(" or ");
      let elsewhere = release.elsewhere.as_ref().map(|what| format!("; {what}"));
      FerriError::unavailable(format!(
        "{} has no build for {on}{}",
        release.title,
        elsewhere.unwrap_or_default()
      ))
    })
  }

  fn root_of(&self, release: &Release) -> PathBuf {
    release
      .parent()
      .map_or_else(|| self.cache_dir.clone(), |parent| self.cache_dir.join(parent))
  }

  async fn newest(&self, release: &Release, build: &Build) -> Result<(String, Origin)> {
    Ok(match &release.source {
      Source::Playwright { name } => {
        let host = self.host.first().map_or("", String::as_str);
        let revision = playwright::browser_revision(self.playwright_browsers().await?, name, host)?;
        let from = on_playwright(name, &revision, &build.asset);
        (revision, from)
      },
      Source::Url { newest, address } => {
        let version = match newest {
          Newest::InPlaywright { name } => playwright::browser_version(self.playwright_browsers().await?, name)?,
          Newest::At { address, field } => self.version_at(&release.title, address, field).await?,
        };
        let url = address_of(address, &build.asset, &version);
        (version, Origin::Url(url))
      },
      Source::GitHub { repository } => self.newest_on_github(release, repository, build).await?,
      Source::Index { address } => {
        let listed = self.newest_listed(&release.title, address).await?;
        (listed.version.clone(), Origin::Index(Box::new(listed)))
      },
      Source::System { .. } => {
        return Err(FerriError::unavailable(format!(
          "{} comes with the system",
          release.title
        )));
      },
    })
  }

  async fn version_at(&self, title: &str, address: &str, field: &str) -> Result<String> {
    let versions: rustc_hash::FxHashMap<String, String> = crate::answer(self.client()?.get(address))
      .await
      .map_err(|e| backend_err(format!("failed to fetch the versions of {title}: {e}")))?
      .json()
      .await
      .map_err(|e| backend_err(format!("failed to parse the versions of {title}: {e}")))?;
    let version = versions.get(field);
    version
      .cloned()
      .ok_or_else(|| backend_err(format!("the versions of {title} have no {field}")))
  }

  async fn newest_on_github(&self, release: &Release, repository: &str, build: &Build) -> Result<(String, Origin)> {
    let title = &release.title;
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
    let newest: OnGitHub = crate::answer(request)
      .await
      .map_err(|e| backend_err(format!("failed to resolve the latest {title} release: {e}")))?
      .json()
      .await
      .map_err(|e| backend_err(format!("failed to parse the latest {title} release: {e}")))?;
    let version = newest.tag_name;
    let wanted = &*build.asset;
    let asset = newest
      .assets
      .into_iter()
      .find(|asset| asset.name == wanted)
      .ok_or_else(|| FerriError::unavailable(format!("{title} {version} has no {wanted} build")))?;
    let sha256 = asset
      .digest
      .as_deref()
      .and_then(|digest| digest.strip_prefix("sha256:"))
      .ok_or_else(|| backend_err(format!("GitHub lists no SHA-256 for {wanted}")))?
      .to_owned();
    let url = asset.browser_download_url;
    Ok((version, Origin::Checked { url, sha256 }))
  }

  async fn install_version<F>(
    &self,
    release: &Release,
    build: &Build,
    version: String,
    from: Origin,
    progress: &F,
  ) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    let dir = self.cache_dir.join(format!("{}{version}", release.dir));
    let is_exact = matches!(release.source, Source::Playwright { .. });
    let marker = Marker {
      name: DOWNLOADED,
      holds: if is_exact {
        build.asset.to_string()
      } else {
        version.clone()
      },
      is_exact,
    };
    // An installed build may still lack a library, so it is done when that is seen to.
    let done = Mutex::new(None);
    let path = self
      .put(release, build, &dir, &marker, &version, from, &|event| match event {
        InstallProgress::Complete { .. } | InstallProgress::AlreadyInstalled { .. } => {
          *done.lock().unwrap_or_else(PoisonError::into_inner) = Some(event);
        },
        event => progress(event),
      })
      .await?;
    #[cfg(target_os = "linux")]
    self.add_webkit_libraries(&dir, &build.asset, progress).await?;
    if let Some(event) = done.into_inner().unwrap_or_else(PoisonError::into_inner) {
      progress(event);
    }
    Ok(path)
  }

  /// Have `build` whole in `dir`. It is downloaded and unpacked beside `dir`, under a name of its
  /// own, and then renamed: two installs at once never see, or remove, the half of each other.
  async fn put<F>(
    &self,
    release: &Release,
    build: &Build,
    dir: &Path,
    marker: &Marker,
    version: &str,
    from: Origin,
    progress: &F,
  ) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    let whole = async || {
      let program = program_in(dir, release)?;
      let is_whole = marker.is_in(dir).await;
      is_whole.then(|| program.to_string_lossy().into_owned())
    };
    let version = version.to_owned();
    if let Some(path) = whole().await {
      progress(InstallProgress::AlreadyInstalled {
        version,
        path: path.clone(),
      });
      return Ok(path);
    }

    let beside = dir.parent().unwrap_or(&self.cache_dir).join(".tmp");
    tokio::fs::create_dir_all(&beside).await?;
    let own = tempfile::tempdir_in(&beside)?;
    let (archive, unpacked) = (own.path().join("download"), own.path().join("unpacked"));
    tokio::fs::create_dir(&archive).await?;
    let archive = self.fetch(release, build, from, &version, &archive, progress).await?;

    progress(InstallProgress::Extracting);
    let program = unpacked.join(&*build.program);
    let (to, name) = (unpacked.clone(), build.program.to_string());
    tokio::task::spawn_blocking(move || archive::unpack(&archive, &to, &name))
      .await
      .map_err(|e| backend_err(format!("extract task failed: {e}")))??;
    if !program.is_file() {
      return Err(backend_err(format!(
        "extraction completed but {} has no {}",
        release.title, build.program
      )));
    }
    #[cfg(unix)]
    {
      use std::os::unix::fs::PermissionsExt;
      std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))?;
    }
    tokio::fs::write(unpacked.join(marker.name), &marker.holds).await?;

    if let Some(path) = whole().await {
      progress(InstallProgress::AlreadyInstalled {
        version,
        path: path.clone(),
      });
      return Ok(path);
    }
    if dir.exists() {
      tokio::fs::remove_dir_all(dir).await?;
    }
    renamed(&unpacked, dir).await?;
    let path = dir.join(&*build.program).to_string_lossy().into_owned();
    progress(InstallProgress::Complete {
      version,
      path: path.clone(),
    });
    Ok(path)
  }

  /// Download the asset of `build` into `dir` and answer where it is.
  async fn fetch<F>(
    &self,
    release: &Release,
    build: &Build,
    from: Origin,
    version: &str,
    dir: &Path,
    progress: &F,
  ) -> Result<PathBuf>
  where
    F: Fn(InstallProgress),
  {
    let title = &*release.title;
    let (urls, sha256) = match from {
      Origin::Playwright(path) => (self.on_hosts(&path)?, None),
      Origin::Url(url) => (vec![url], None),
      Origin::Checked { url, sha256 } => (vec![url], Some(sha256)),
      Origin::Index(listed) => {
        let (url, sha256) = self.listed_asset(title, &listed, &build.asset).await?;
        (vec![url], Some(sha256))
      },
    };
    let name = urls.first().and_then(|url| url.rsplit('/').next());
    let archive = dir.join(name.filter(|name| !name.is_empty()).unwrap_or(version));
    self
      .download(&urls, &archive, sha256.as_deref(), title, progress)
      .await?;
    Ok(archive)
  }

  /// `path` below each of the download hosts.
  pub(crate) fn on_hosts(&self, path: &str) -> Result<Vec<String>> {
    if self.download_hosts.is_empty() {
      return Err(backend_err(format!("no download host is configured for {path}")));
    }
    let hosts = self.download_hosts.iter();
    Ok(
      hosts
        .map(|host| format!("{}/{path}", host.trim_end_matches('/')))
        .collect(),
    )
  }

  /// Download to `dest` from the first of `urls` that serves it, each retried before the next.
  /// It is kept only if its SHA-256 is `sha256`, where there is one.
  pub(crate) async fn download<F>(
    &self,
    urls: &[String],
    dest: &Path,
    sha256: Option<&str>,
    title: &str,
    progress: &F,
  ) -> Result<()>
  where
    F: Fn(InstallProgress),
  {
    let mut last_error = String::new();
    for url in urls {
      for attempt in 1..=DOWNLOAD_RETRIES {
        progress(InstallProgress::Downloading {
          bytes_downloaded: 0,
          total_bytes: None,
        });
        match self.download_file(url, dest, progress).await {
          Ok(()) => return sha256.map_or(Ok(()), |sha256| checked(dest, sha256, title, url)),
          Err(error) => {
            last_error = format!("attempt {attempt}/{DOWNLOAD_RETRIES}: {error}");
            // The next attempt writes the file afresh; a partial one it
            // cannot remove is overwritten there.
            if let Err(error) = tokio::fs::remove_file(dest).await
              && error.kind() != std::io::ErrorKind::NotFound
            {
              tracing::debug!(target: "ferridriver::install", "removing {}: {error}", dest.display());
            }
          },
        }
      }
    }
    Err(backend_err(format!(
      "{title} download failed after exhausting mirrors: {last_error}"
    )))
  }
}

fn on_playwright(name: &str, revision: &str, asset: &str) -> Origin {
  Origin::Playwright(format!("builds/{name}/{revision}/{asset}"))
}

fn address_of(address: &str, asset: &str, version: &str) -> String {
  address.replace("{asset}", asset).replace("{version}", version)
}

fn checked(file: &Path, sha256: &str, title: &str, url: &str) -> Result<()> {
  let digest = crate::sha256_of(file)?;
  if digest.eq_ignore_ascii_case(sha256) {
    return Ok(());
  }
  std::fs::remove_file(file)?;
  Err(backend_err(format!(
    "{title} download {url} has SHA-256 {digest}, expected {sha256}"
  )))
}

/// Something may still read what was just written, such as a scanner on Windows, which then lets
/// nobody rename the directory.
async fn renamed(from: &Path, to: &Path) -> Result<()> {
  let mut pauses = [100, 500, 2000].into_iter();
  loop {
    match tokio::fs::rename(from, to).await {
      Ok(()) => return Ok(()),
      Err(error) => match pauses.next() {
        Some(pause) => tokio::time::sleep(std::time::Duration::from_millis(pause)).await,
        None => {
          return Err(FerriError::io(
            format!("rename {} to {}", from.display(), to.display()),
            error,
          ));
        },
      },
    }
  }
}

/// What comes with the system needs no download: it is there when it answers its version.
async fn in_the_system<F>(
  release: &Release,
  version: &[ferridriver_product::Text],
  build: &Build,
  progress: &F,
) -> Result<String>
where
  F: Fn(InstallProgress),
{
  let path = build.program.to_string();
  let Some((program, arguments)) = version.split_first() else {
    return Err(backend_err(format!("nothing tells the version of {}", release.title)));
  };
  let answer = tokio::process::Command::new(&**program)
    .args(arguments.iter().map(|argument| &**argument))
    .kill_on_drop(true)
    .output();
  let output = tokio::time::timeout(std::time::Duration::from_secs(10), answer)
    .await
    .map_err(|_| FerriError::timeout(format!("asking {program} for its version"), 10_000))??;
  if !output.status.success() {
    return Err(backend_err(format!(
      "{program} did not answer its version: {}",
      String::from_utf8_lossy(&output.stderr)
    )));
  }
  let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
  if version.is_empty() {
    return Err(backend_err(format!("{program} answered no version")));
  }
  progress(InstallProgress::AlreadyInstalled {
    version,
    path: path.clone(),
  });
  Ok(path)
}

/// Whether a process runs a program in `dir`.
#[cfg(unix)]
async fn is_running_from(dir: &Path) -> bool {
  let listed = tokio::process::Command::new("ps")
    .args(["-A", "-ww", "-o", "args="])
    .output()
    .await;
  let program = format!("{}/", dir.display());
  listed.is_ok_and(|listed| String::from_utf8_lossy(&listed.stdout).contains(&program))
}

/// Whether a process runs a program in `dir`: Windows then lets nobody rename
/// the directory.
#[cfg(not(unix))]
async fn is_running_from(dir: &Path) -> bool {
  let aside = dir.with_extension("leaving");
  if tokio::fs::rename(dir, &aside).await.is_err() {
    return true;
  }
  let _ = tokio::fs::rename(&aside, dir).await;
  false
}
