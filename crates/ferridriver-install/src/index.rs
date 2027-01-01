//! Releases that a project lists itself: downloads with their SHA-256, and
//! an apt repository whose packages are unpacked and not installed.

use super::{BrowserInstaller, backend_err};
use ferridriver_error::{FerriError, Result};

#[derive(serde::Deserialize)]
struct Releases {
  releases: Vec<Listed>,
}

#[derive(serde::Deserialize)]
pub(crate) struct Listed {
  pub(crate) version: String,
  #[serde(default)]
  downloads: Vec<Download>,
  #[serde(default)]
  repositories: Repositories,
}

#[derive(serde::Deserialize)]
struct Download {
  platform: String,
  #[serde(default)]
  architecture: Option<String>,
  url: String,
  sha256: String,
}

#[derive(serde::Deserialize, Default)]
struct Repositories {
  #[serde(default)]
  apt: Option<AptRepository>,
}

#[derive(serde::Deserialize)]
struct AptRepository {
  package: String,
  systems: Vec<AptSystem>,
}

#[derive(serde::Deserialize)]
struct AptSystem {
  id: String,
  version_id: String,
  sources: String,
  architectures: Vec<String>,
}

impl BrowserInstaller {
  /// The newest release of the list at `address`.
  pub(crate) async fn newest_listed(&self, title: &str, address: &str) -> Result<Listed> {
    let list: Releases = crate::answer(self.client()?.get(address))
      .await
      .map_err(|e| backend_err(format!("failed to fetch {title} releases: {e}")))?
      .json()
      .await
      .map_err(|e| backend_err(format!("failed to parse {title} releases: {e}")))?;
    let newest = list.releases.into_iter().next();
    newest.ok_or_else(|| backend_err(format!("{title} publishes no release")))
  }

  /// The address and the SHA-256 of `asset` in `release`: `platform architecture` among its
  /// downloads, or `apt architecture` in its repository.
  pub(crate) async fn listed_asset(&self, title: &str, release: &Listed, asset: &str) -> Result<(String, String)> {
    let (platform, arch) = asset.split_once(' ').unwrap_or((asset, ""));
    if platform == "apt" {
      return self.apt_package(title, release, arch).await;
    }
    release
      .downloads
      .iter()
      .find(|download| download.platform == platform && download.architecture.as_deref() == Some(arch))
      .map(|download| (download.url.clone(), download.sha256.clone()))
      .ok_or_else(|| {
        FerriError::unavailable(format!(
          "{title} {} has no build for {platform} on {arch}",
          release.version
        ))
      })
  }

  /// The `Packages` index that the package is listed in is checked against the repository's
  /// `Release` file.
  async fn apt_package(&self, title: &str, release: &Listed, arch: &str) -> Result<(String, String)> {
    let apt = release
      .repositories
      .apt
      .as_ref()
      .ok_or_else(|| FerriError::unavailable(format!("{title} {} has no Linux package", release.version)))?;
    let os_release = crate::host::os_release();
    let field = |key: &str| {
      os_release
        .lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
        .map_or_default(|value| value.trim_matches('"').to_owned())
    };
    let (id, version_id) = (field("ID"), field("VERSION_ID"));
    let candidates: Vec<&AptSystem> = apt
      .systems
      .iter()
      .filter(|system| system.architectures.iter().any(|a| a == arch))
      .collect();
    // The host's own release if it is listed, otherwise the oldest one,
    // whose glibc the most hosts have.
    let system = candidates
      .iter()
      .find(|system| system.id == id && system.version_id == version_id)
      .or_else(|| candidates.first())
      .ok_or_else(|| FerriError::unavailable(format!("{title} publishes no Linux package for {arch}")))?;

    let client = self.client()?;
    let text = |url: String| async move {
      crate::answer(client.get(&url))
        .await
        .map_err(|e| backend_err(format!("failed to fetch {url}: {e}")))?
        .text()
        .await
        .map_err(|e| backend_err(format!("failed to read {url}: {e}")))
    };
    let sources = text(system.sources.clone()).await?;
    let source = |key: &str| {
      sources
        .lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
        .and_then(|value| value.split_whitespace().next())
        .map(ToOwned::to_owned)
        .ok_or_else(|| backend_err(format!("{title}'s apt source names no {key}")))
    };
    let uri = source("URIs")?;
    let uri = uri.trim_end_matches('/');
    let suite = source("Suites")?;
    let component = source("Components")?;
    let index = format!("{component}/binary-{arch}/Packages");
    let release_file = text(format!("{uri}/dists/{suite}/Release")).await?;
    let packages = text(format!("{uri}/dists/{suite}/{index}")).await?;
    let listed = release_file
      .lines()
      .skip_while(|line| !line.starts_with("SHA256:"))
      .skip(1)
      .take_while(|line| line.starts_with(' '))
      .find_map(|line| {
        let mut fields = line.split_whitespace();
        let (hash, _, name) = (fields.next()?, fields.next()?, fields.next()?);
        (name == index).then(|| hash.to_owned())
      })
      .ok_or_else(|| backend_err(format!("{title}'s apt Release lists no {index}")))?;
    if super::sha256_hex(packages.as_bytes()) != listed {
      return Err(backend_err(format!(
        "{title}'s {index} does not match the SHA-256 its Release lists"
      )));
    }
    let (filename, sha256) = package_entry(&packages, &apt.package, &release.version).ok_or_else(|| {
      backend_err(format!(
        "{title}'s {index} lists no {} {}",
        apt.package, release.version
      ))
    })?;
    Ok((format!("{uri}/{filename}"), sha256))
  }
}

/// The `Filename` and `SHA256` of `package` at `version` in an apt
/// `Packages` index.
fn package_entry(index: &str, package: &str, version: &str) -> Option<(String, String)> {
  index.split("\n\n").find_map(|stanza| {
    let field = |key: &str| {
      stanza
        .lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
        .map(str::trim)
    };
    let matches = field("Package") == Some(package)
      && field("Version").is_some_and(|listed| listed.split('-').next() == Some(version));
    if !matches {
      return None;
    }
    Some((field("Filename")?.to_owned(), field("SHA256")?.to_owned()))
  })
}

#[cfg(test)]
mod tests {
  #[test]
  fn finds_the_release_build_in_an_apt_index() {
    let index = "Package: ladybird\nVersion: 2026.47.6-1~ubuntu24.04\nFilename: pool/a.deb\nSHA256: aa\n\nPackage: ladybird\nVersion: 2026.47.7-1~ubuntu24.04\nFilename: pool/b.deb\nSHA256: bb\n";
    assert_eq!(
      super::package_entry(index, "ladybird", "2026.47.7"),
      Some(("pool/b.deb".to_owned(), "bb".to_owned()))
    );
    assert_eq!(super::package_entry(index, "ladybird", "2026.48.1"), None);
  }
}
