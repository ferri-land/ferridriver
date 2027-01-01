//! The libraries of Ubuntu 24.04 that its `WebKit` build is linked with, for the other
//! distributions that get this build. They have these in another major version, which no package of
//! theirs changes. The build's own launcher looks in `sys/lib` for libraries.

use std::path::{Path, PathBuf};

use ferridriver_error::Result;

use crate::{BrowserInstaller, InstallProgress, backend_err};

/// A package of Ubuntu 24.04, from Launchpad, which keeps every version there was.
#[derive(Debug, PartialEq, Eq)]
struct Package {
  file: &'static str,
  sha256_x64: &'static str,
  sha256_arm64: &'static str,
  libraries: &'static [&'static str],
}

const PACKAGES: [Package; 2] = [
  Package {
    file: "libicu74_74.2-1ubuntu3.3",
    sha256_x64: "8f7ffb2b03dbad52edd6244b80ea17a08c6ac72852a0755c799cfa0ad29548d0",
    sha256_arm64: "a5abce487148a526b674ada9f9e01506055d5f66ff3dcc540cb0c507d8cd1b73",
    libraries: &["libicudata.so.74", "libicui18n.so.74", "libicuuc.so.74"],
  },
  Package {
    file: "libxml2_2.9.14+dfsg-1.3ubuntu3.10",
    sha256_x64: "c5a065f85c1e6f605741e365e40cad71c3ceb0e85e2791400bd35b8896e12ad1",
    sha256_arm64: "a80d5bb7f41abae8cf3bd822672f732bd91eef8f2fabdadec3beab02acd1ca01",
    libraries: &["libxml2.so.2"],
  },
];

impl BrowserInstaller {
  /// Put what this host lacks of [`PACKAGES`] beside the `WebKit` in `install_dir`. Ubuntu 24.04
  /// itself has them from `--with-deps`.
  pub(crate) async fn add_webkit_libraries<F>(&self, install_dir: &Path, archive: &str, progress: &F) -> Result<()>
  where
    F: Fn(InstallProgress),
  {
    let os_release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    if !archive.starts_with("webkit-ubuntu-24.04") || is_ubuntu_24_04(&os_release) {
      return Ok(());
    }
    let mut lacking = Vec::new();
    // The one with windows and the one without.
    for browser in ["minibrowser-gtk", "minibrowser-wpe"].map(|name| install_dir.join(name)) {
      let missing = missing_libraries(&browser).await?;
      lacking.extend(
        PACKAGES
          .iter()
          .flat_map(|package| package.libraries.iter().map(move |library| (package, *library)))
          .filter(|(_, library)| missing.iter().any(|missing| missing == library))
          .map(|(package, library)| (package, library, browser.join("sys/lib"))),
      );
    }
    for package in &PACKAGES {
      let wanted: Vec<(&str, PathBuf)> = lacking
        .iter()
        .filter(|(of, ..)| *of == package)
        .map(|(_, library, to)| (*library, to.join(library)))
        .collect();
      if !wanted.is_empty() {
        self.copy_from_package(package, wanted, progress).await?;
      }
    }
    Ok(())
  }

  async fn copy_from_package<F>(
    &self,
    package: &Package,
    wanted: Vec<(&'static str, PathBuf)>,
    progress: &F,
  ) -> Result<()>
  where
    F: Fn(InstallProgress),
  {
    let (arch, folder, sha256) = match std::env::consts::ARCH {
      "aarch64" => ("arm64", "aarch64-linux-gnu", package.sha256_arm64),
      _ => ("amd64", "x86_64-linux-gnu", package.sha256_x64),
    };
    let file = format!("{}_{arch}.deb", package.file);
    let tmp_dir = self.cache_dir.join(".tmp");
    tokio::fs::create_dir_all(&tmp_dir).await?;
    let deb = tmp_dir.join(&file);
    let url = format!("https://launchpad.net/ubuntu/+archive/primary/+files/{file}");
    self
      .download_verified(&url, &deb, sha256, package.file, progress)
      .await?;
    progress(InstallProgress::Extracting);
    tokio::task::spawn_blocking(move || {
      let unpacked = tempfile::tempdir_in(&tmp_dir)?;
      crate::archive::extract_deb(&deb, unpacked.path())?;
      std::fs::remove_file(&deb)?;
      let libraries = unpacked.path().join("usr/lib").join(folder);
      for (library, to) in wanted {
        // Whole under its name or not there: another install may have a browser start meanwhile.
        let whole = to.with_extension("part");
        std::fs::copy(libraries.join(library), &whole)?;
        std::fs::rename(&whole, &to)?;
      }
      Ok(())
    })
    .await
    .map_err(|error| backend_err(format!("extract task failed: {error}")))?
  }
}

fn is_ubuntu_24_04(os_release: &str) -> bool {
  let has = |wanted: &str| os_release.lines().any(|line| line.replace('"', "") == wanted);
  has("ID=ubuntu") && has("VERSION_ID=24.04")
}

/// The libraries that the loader does not find for the browser in `dir`.
async fn missing_libraries(dir: &Path) -> Result<Vec<String>> {
  let own = std::env::join_paths([dir.join("lib"), dir.join("sys/lib")])
    .map_err(|error| backend_err(format!("{}: {error}", dir.display())))?;
  let output = tokio::process::Command::new("ldd")
    .arg(dir.join("bin/MiniBrowser"))
    .env("LD_LIBRARY_PATH", own)
    .stdin(std::process::Stdio::null())
    .output()
    .await?;
  Ok(not_found(&String::from_utf8_lossy(&output.stdout)))
}

fn not_found(ldd: &str) -> Vec<String> {
  ldd
    .lines()
    .filter_map(|line| line.trim().strip_suffix("=> not found"))
    .map(|name| name.trim().to_owned())
    .collect()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn what_the_loader_does_not_find_is_named() {
    let ldd = "\tlinux-vdso.so.1 (0x00007f)\n\tlibicuuc.so.74 => not found\n\tlibc.so.6 => /usr/lib/libc.so.6 (0x00007f)\n\tlibxml2.so.2 => not found\n";
    assert_eq!(not_found(ldd), ["libicuuc.so.74", "libxml2.so.2"]);
  }

  #[test]
  fn only_the_distribution_of_the_build_has_its_libraries() {
    assert!(is_ubuntu_24_04("NAME=\"Ubuntu\"\nID=ubuntu\nVERSION_ID=\"24.04\"\n"));
    assert!(!is_ubuntu_24_04("ID=ubuntu\nVERSION_ID=\"25.10\"\n"));
    assert!(!is_ubuntu_24_04("ID=omarchy\nID_LIKE=arch\n"));
  }
}
