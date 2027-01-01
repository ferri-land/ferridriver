//! Unpacking what browsers are published in.

use std::path::Path;

use ferridriver_error::{FerriError, Result};

use crate::backend_err;

/// Unpack `archive`, whose kind its name tells, into `dest`. What is no archive is a program, and
/// becomes `program` below `dest`.
pub(crate) fn unpack(archive: &Path, dest: &Path, program: &str) -> Result<()> {
  std::fs::create_dir_all(dest)?;
  let name = archive.to_string_lossy();
  let is = |ending: &str| name.ends_with(ending);
  if is(".zip") {
    extract_zip(archive, dest)
  } else if is(".tar.xz") {
    extract_tar_xz(archive, dest)
  } else if is(".dmg") {
    extract_dmg(archive, dest)
  } else if is(".deb") {
    extract_deb(archive, dest)
  } else if is(".exe") {
    extract_installer(archive, dest)
  } else if is(".gz") {
    Ok(gunzip(archive, &dest.join(program))?)
  } else {
    std::fs::copy(archive, dest.join(program))?;
    Ok(())
  }
}

fn gunzip(from: &Path, to: &Path) -> std::io::Result<()> {
  let mut packed = flate2::read::GzDecoder::new(std::fs::File::open(from)?);
  std::io::copy(&mut packed, &mut std::fs::File::create(to)?).map(|_| ())
}

#[cfg(not(windows))]
fn extract_installer(_: &Path, _: &Path) -> Result<()> {
  Err(FerriError::unavailable(
    "a Windows installer is unpacked only on Windows",
  ))
}

/// Unpack Mozilla's Windows installer without running it. The installer is
/// a 7-Zip self-extractor (a stub, then a 7z archive whose `core/` is the
/// browser), so its `core/` is read straight out of the archive. Running it
/// with `/ExtractDir`, as Puppeteer does, waits forever where there is no
/// desktop (a service, an SSH session, a CI runner).
#[cfg(windows)]
fn extract_installer(installer: &Path, dest: &Path) -> Result<()> {
  const SIGNATURE: &[u8] = b"7z\xBC\xAF\x27\x1C";
  let bytes = std::fs::read(installer)?;
  // The stub may hold the signature bytes too, so each match is tried.
  let mut archive = bytes
    .windows(SIGNATURE.len())
    .enumerate()
    .filter(|(_, window)| *window == SIGNATURE)
    .find_map(|(start, _)| {
      sevenz_rust2::ArchiveReader::new(std::io::Cursor::new(&bytes[start..]), sevenz_rust2::Password::empty()).ok()
    })
    .ok_or_else(|| backend_err(format!("{} holds no 7z archive", installer.display())))?;
  archive
    .for_each_entries(|entry, reader| {
      let name = entry.name().replace('\\', "/");
      if !name.starts_with("core/") {
        return Ok(true);
      }
      let relative = Path::new(&name);
      if relative
        .components()
        .any(|component| !matches!(component, std::path::Component::Normal(_)))
      {
        return Err(sevenz_rust2::Error::Other(format!("{name} leaves the archive").into()));
      }
      let target = dest.join(relative);
      if entry.is_directory() {
        std::fs::create_dir_all(&target)?;
      } else {
        if let Some(parent) = target.parent() {
          std::fs::create_dir_all(parent)?;
        }
        std::io::copy(reader, &mut std::fs::File::create(&target)?)?;
      }
      Ok(true)
    })
    .map_err(|error| backend_err(format!("unpacking {}: {error}", installer.display())))
}

/// Extract a .tar.xz archive.
pub(crate) fn extract_tar_xz(archive_path: &Path, dest: &Path) -> Result<()> {
  let file = std::fs::File::open(archive_path)?;
  let decoder = liblzma::read::XzDecoder::new(file);
  let mut archive = tar::Archive::new(decoder);
  archive.unpack(dest)?;
  Ok(())
}

/// Extract a .dmg (macOS disk image) by mounting, copying, and unmounting.
/// Same approach as Puppeteer: hdiutil attach -> cp -R -> hdiutil detach.
pub(crate) fn extract_dmg(dmg_path: &Path, dest: &Path) -> Result<()> {
  // Mount the DMG
  let output = std::process::Command::new("hdiutil")
    .args(["attach", "-nobrowse", "-noautoopen"])
    .arg(dmg_path)
    .output()?;

  if !output.status.success() {
    return Err(backend_err(format!(
      "hdiutil attach failed: {}",
      String::from_utf8_lossy(&output.stderr)
    )));
  }

  let stdout = String::from_utf8_lossy(&output.stdout);
  let mount_path = stdout
    .lines()
    .filter_map(|line| {
      let parts: Vec<&str> = line.split('\t').collect();
      parts.last().map(|p| p.trim().to_string())
    })
    .find(|p| p.starts_with("/Volumes/"))
    .ok_or_else(|| backend_err("could not find volume mount path in hdiutil output"))?;

  // Find the .app directory inside the mount
  let result = (|| -> Result<()> {
    let entries = std::fs::read_dir(&mount_path)?;
    let app_name = entries
      .filter_map(std::result::Result::ok)
      .find(|e| e.file_name().to_string_lossy().ends_with(".app"))
      .ok_or_else(|| backend_err("no .app found in mounted DMG"))?;

    let source = std::path::Path::new(&mount_path).join(app_name.file_name());

    // cp -R to destination
    let status = std::process::Command::new("cp")
      .args(["-R"])
      .arg(&source)
      .arg(dest)
      .status()?;

    if !status.success() {
      return Err(backend_err(format!("cp -R failed to copy {}", source.display())));
    }
    Ok(())
  })();

  // Always detach the DMG
  let _ = std::process::Command::new("hdiutil")
    .args(["detach", &mount_path, "-quiet"])
    .status();

  result
}

// ---------------------------------------------------------------------------
// Zip extraction
// ---------------------------------------------------------------------------

/// What Playwright's Android driver archive holds: the driver and the
/// instrumentation target it runs in.
pub const ANDROID_DRIVER_APKS: [&str; 2] = ["android-driver.apk", "android-driver-target.apk"];

/// Whether a symlink at `link` (relative to the archive root) pointing at
/// `target` resolves inside the archive.
#[cfg(any(unix, test))]
pub(crate) fn link_stays_inside(link: &Path, target: &Path) -> bool {
  use std::path::Component;
  if target.is_absolute() {
    return false;
  }
  let mut depth: usize = link.parent().map_or(0, |parent| parent.components().count());
  for component in target.components() {
    match component {
      Component::Normal(_) => depth += 1,
      Component::CurDir => {},
      Component::ParentDir => match depth.checked_sub(1) {
        Some(up) => depth = up,
        None => return false,
      },
      Component::RootDir | Component::Prefix(_) => return false,
    }
  }
  true
}

pub(crate) fn extract_zip(zip_path: &Path, dest: &Path) -> Result<()> {
  let file = std::fs::File::open(zip_path)?;
  let mut archive = zip::ZipArchive::new(file).map_err(|e| backend_err(format!("failed to read zip archive: {e}")))?;

  for i in 0..archive.len() {
    let mut entry = archive
      .by_index(i)
      .map_err(|e| backend_err(format!("failed to read zip entry {i}: {e}")))?;

    // An entry named `/etc/x` or `../x` would land outside `dest`.
    let relative = entry
      .enclosed_name()
      .ok_or_else(|| backend_err(format!("zip entry {i} has a path outside the archive")))?;
    let out_path = dest.join(&relative);

    if entry.is_dir() {
      std::fs::create_dir_all(&out_path)?;
      continue;
    }

    if let Some(parent) = out_path.parent() {
      std::fs::create_dir_all(parent)?;
    }

    // Symlink entries: file content IS the link target. Required for
    // Playwright WebKit bundles (libwebkitgtk-6.0.so.4 → ...so.4.17.1).
    // ZIP encodes symlinks as regular file entries with the unix mode
    // bits S_IFLNK (0o120000) set.
    #[cfg(unix)]
    {
      use std::io::Read;
      use std::os::unix::fs::PermissionsExt;
      if let Some(mode) = entry.unix_mode() {
        if mode & 0o170_000 == 0o120_000 {
          let mut target = String::new();
          entry.read_to_string(&mut target)?;
          if !link_stays_inside(&relative, Path::new(&target)) {
            return Err(backend_err(format!(
              "zip entry {} links outside the archive: {target}",
              relative.display()
            )));
          }
          // Replace any pre-existing entry — zip ordering is not stable.
          let _ = std::fs::remove_file(&out_path);
          std::os::unix::fs::symlink(&target, &out_path)?;
          continue;
        }
        let mut out_file = std::fs::File::create(&out_path)?;
        std::io::copy(&mut entry, &mut out_file)?;
        // Permission bits only: setuid, setgid and sticky from an archive
        // are never wanted on a browser build.
        let _ = std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(mode & 0o777));
        continue;
      }
    }

    let mut out_file = std::fs::File::create(&out_path)?;
    std::io::copy(&mut entry, &mut out_file)?;
  }

  Ok(())
}

/// Unpack the `data.tar` member of a Debian package into `dest`. A
/// package is an `ar` archive of `debian-binary`, `control.tar.*` and
/// `data.tar.*`.
pub(crate) fn extract_deb(deb: &Path, dest: &Path) -> Result<()> {
  let bytes = std::fs::read(deb)?;
  let (name, data) = ar_members(&bytes)?
    .into_iter()
    .find(|(name, _)| name.starts_with("data.tar"))
    .ok_or_else(|| backend_err("the Debian package holds no data archive"))?;
  match name.as_str() {
    "data.tar.xz" => tar::Archive::new(liblzma::read::XzDecoder::new(data)).unpack(dest)?,
    "data.tar.zst" => tar::Archive::new(zstd::stream::read::Decoder::new(data)?).unpack(dest)?,
    "data.tar.gz" => tar::Archive::new(flate2::read::GzDecoder::new(data)).unpack(dest)?,
    "data.tar" => tar::Archive::new(data).unpack(dest)?,
    other => {
      return Err(FerriError::unavailable(format!(
        "the Debian package's {other} is in a compression ferridriver does not read"
      )));
    },
  }
  Ok(())
}

/// The members of a System V `ar` archive: an `!<arch>` line, then per
/// member a 60-byte header (name, mtime, uid, gid, mode, decimal size, and
/// a two-byte terminator) and its data, padded to an even length.
fn ar_members(bytes: &[u8]) -> Result<Vec<(String, &[u8])>> {
  let mut rest = bytes
    .strip_prefix(b"!<arch>\n")
    .ok_or_else(|| backend_err("the Debian package is not an ar archive"))?;
  let mut members = Vec::new();
  while rest.len() >= 60 {
    let (header, after) = rest.split_at(60);
    let name = String::from_utf8_lossy(&header[..16])
      .trim_end()
      .trim_end_matches('/')
      .to_owned();
    let size: usize = std::str::from_utf8(&header[48..58])
      .ok()
      .and_then(|size| size.trim().parse().ok())
      .ok_or_else(|| backend_err("the Debian package has a malformed member header"))?;
    let data = after
      .get(..size)
      .ok_or_else(|| backend_err("the Debian package is truncated"))?;
    members.push((name, data));
    rest = after.get(size + size % 2..).unwrap_or_default();
  }
  Ok(members)
}

#[cfg(test)]
mod tests {
  #[test]
  fn reads_the_members_of_an_ar_archive() {
    let mut archive = b"!<arch>\n".to_vec();
    for (name, data) in [("debian-binary", &b"2.0\n"[..]), ("data.tar.xz", &b"abc"[..])] {
      archive.extend(format!("{name:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", 0, 0, 0, 100_644, data.len()).as_bytes());
      archive.extend(data);
      if data.len() % 2 == 1 {
        archive.push(b'\n');
      }
    }
    let members = super::ar_members(&archive).unwrap();
    assert_eq!(members[0], ("debian-binary".to_owned(), &b"2.0\n"[..]));
    assert_eq!(members[1], ("data.tar.xz".to_owned(), &b"abc"[..]));
  }

  #[test]
  fn unpacks_a_program_that_is_compressed_or_as_it_is() {
    use std::io::Write as _;
    let dir = tempfile::tempdir().unwrap();
    let packed = dir.path().join("a.gz");
    let mut encoder =
      flate2::write::GzEncoder::new(std::fs::File::create(&packed).unwrap(), flate2::Compression::fast());
    encoder.write_all(b"an executable").unwrap();
    encoder.finish().unwrap();
    let plain = dir.path().join("a-linux");
    std::fs::write(&plain, b"an executable").unwrap();
    for archive in [packed, plain] {
      let dest = tempfile::tempdir().unwrap();
      super::unpack(&archive, dest.path(), "browser").unwrap();
      assert_eq!(std::fs::read(dest.path().join("browser")).unwrap(), b"an executable");
    }
  }
}
