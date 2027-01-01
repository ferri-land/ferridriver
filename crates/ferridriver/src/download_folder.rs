//! A folder that keeps what the pages of a browser download.
//!
//! A [`Download`] is the browser's: its file has an opaque name in a
//! temporary directory, and goes when the page does. A [`DownloadFolder`] is the caller's. Every
//! page watched copies its downloads there as they finish, under the name
//! the site gave them, whether or not a script listens for them.
//!
//! Both the names and the bytes are the site's to choose, so a name never
//! leaves the folder, and a download is given up when it is larger or takes
//! longer than [`FolderLimits`] allow. It stays listed then, with the reason.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use sha2::{Digest as _, Sha256};

use crate::backend::AnyPage;
use crate::download::Download;
use crate::error::Result;

/// How often a download under way is measured.
const MEASURED_EVERY: Duration = Duration::from_millis(200);
/// Bytes of a name, which every file system takes with what is added to it.
const MAX_NAME: usize = 200;
/// Bytes of a name's extension that are kept when the name is cut.
const MAX_EXTENSION: usize = 16;

/// What a folder takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderLimits {
  /// The largest file.
  pub file_bytes: u64,
  /// Files, with those that were there from the start.
  pub files: usize,
  /// Bytes of all files together.
  pub total_bytes: u64,
  /// How long one download may take.
  pub time: Duration,
}

impl Default for FolderLimits {
  fn default() -> Self {
    Self {
      file_bytes: 100 << 20,
      files: 100,
      total_bytes: 500 << 20,
      time: Duration::from_mins(10),
    }
  }
}

/// How far a file of the folder is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum FileState {
  /// Still downloading.
  Pending,
  /// There, whole.
  Saved { bytes: u64, sha256: String },
  /// Not there, and why.
  Failed { reason: String },
}

/// A file of the folder, or one it did not take.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FolderFile {
  /// Its name in the folder, which no other file there has.
  pub name: String,
  /// Where it was downloaded from; none for a file that was there from the
  /// start.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub url: Option<String>,
  #[serde(flatten)]
  pub state: FileState,
}

/// See the [module](self).
#[derive(Clone)]
pub struct DownloadFolder {
  inner: Arc<Inner>,
}

struct Inner {
  dir: PathBuf,
  limits: FolderLimits,
  kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
  files: Vec<FolderFile>,
  /// Downloads past the limit on files, beyond those listed as refused.
  unlisted: usize,
}

impl DownloadFolder {
  /// The folder at `dir`, made if it is not there. Files already in it are
  /// listed and count towards `limits`.
  ///
  /// # Errors
  ///
  /// Fails when the directory cannot be made or read.
  pub fn open(dir: impl AsRef<Path>, limits: FolderLimits) -> Result<Self> {
    std::fs::create_dir_all(&dir)?;
    let dir = std::fs::canonicalize(&dir)?;
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
      let entry = entry?;
      let Ok(name) = entry.file_name().into_string() else {
        continue;
      };
      if name.starts_with('.') || !entry.file_type()?.is_file() {
        continue;
      }
      let (bytes, sha256) = copy(&entry.path(), &mut std::io::sink(), u64::MAX)?;
      files.push(FolderFile {
        name,
        url: None,
        state: FileState::Saved { bytes, sha256 },
      });
    }
    files.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    Ok(Self {
      inner: Arc::new(Inner {
        dir,
        limits,
        kept: Mutex::new(Kept { files, unlisted: 0 }),
      }),
    })
  }

  /// Where the files are.
  #[must_use]
  pub fn dir(&self) -> &Path {
    &self.inner.dir
  }

  /// What the folder takes.
  #[must_use]
  pub fn limits(&self) -> FolderLimits {
    self.inner.limits
  }

  /// Every file, in the order they came.
  #[must_use]
  pub fn files(&self) -> Vec<FolderFile> {
    self.lock().files.clone()
  }

  /// Downloads that were refused after so many that they are not listed.
  #[must_use]
  pub fn unlisted(&self) -> usize {
    self.lock().unlisted
  }

  /// Where the file called `name` is, when it is there whole.
  #[must_use]
  pub fn path_of(&self, name: &str) -> Option<PathBuf> {
    let kept = self.lock();
    let file = kept.files.iter().find(|file| file.name == name)?;
    matches!(file.state, FileState::Saved { .. }).then(|| self.inner.dir.join(&file.name))
  }

  /// Keeps what `page` downloads from now on. Once for each page is enough,
  /// and more often changes nothing.
  pub(crate) fn watch(&self, page: &AnyPage) {
    let folder = self.clone();
    let watched = page.download_manager().keep_with(Arc::new(move |download: &Download| {
      folder.keep(download.clone());
      true
    }));
    if watched {
      let page = page.clone();
      tokio::spawn(async move {
        if let Err(error) = page.enable_download_behavior().await {
          tracing::warn!(target: "ferridriver::download", %error, "the browser does not report downloads");
        }
      });
    }
  }

  fn lock(&self) -> std::sync::MutexGuard<'_, Kept> {
    self.inner.kept.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn keep(&self, download: Download) {
    let limits = self.inner.limits;
    let (name, refused) = {
      let mut kept = self.lock();
      let refused = kept.files.len() >= limits.files;
      // As many again are listed as refused, then only counted: a page can
      // start downloads for as long as it likes.
      if kept.files.len() >= limits.files.saturating_mul(2) {
        kept.unlisted += 1;
        (None, true)
      } else {
        let name = unique(&safe_name(&download.suggested_filename()), &kept.files);
        kept.files.push(FolderFile {
          name: name.clone(),
          url: Some(shown_url(download.url())),
          state: FileState::Pending,
        });
        (Some(name), refused)
      }
    };
    let refused = refused.then(|| format!("there are {} files already, and no more are kept", limits.files));
    if let (Some(name), Some(reason)) = (&name, &refused) {
      self.settle(name, FileState::Failed { reason: reason.clone() });
    }
    let folder = self.clone();
    tokio::spawn(async move {
      let ended = folder.follow(&download, refused).await;
      let Some(name) = name else { return };
      let state = match ended {
        Ok(path) => folder.take(&name, path).await,
        Err(reason) => FileState::Failed { reason },
      };
      folder.settle(&name, state);
    });
  }

  /// Waits for the download, and stops it as soon as it may not go on.
  async fn follow(&self, download: &Download, refused: Option<String>) -> std::result::Result<PathBuf, String> {
    let limits = self.inner.limits;
    let started = tokio::time::Instant::now();
    let ended = download.path();
    tokio::pin!(ended);
    loop {
      tokio::select! {
        ended = &mut ended => {
          return match (refused, ended) {
            (Some(reason), _) => Err(reason),
            (None, ended) => ended.map_err(|error| error.to_string()),
          };
        },
        () = tokio::time::sleep(MEASURED_EVERY) => {},
      }
      let received = download.received().await;
      let why = if let Some(reason) = &refused {
        reason.clone()
      } else if received.is_some_and(|received| received > limits.file_bytes) {
        too_large(limits.file_bytes)
      } else if started.elapsed() > limits.time {
        format!("the download did not finish within {} s", limits.time.as_secs())
      } else {
        continue;
      };
      // WebKit's network process ends over a download cancelled before its
      // file is there, and takes every page's connections with it.
      if received.is_none() && started.elapsed() <= limits.time {
        continue;
      }
      if let Err(error) = download.cancel().await {
        tracing::debug!(target: "ferridriver::download", %error, "a download could not be cancelled");
      }
      return Err(why);
    }
  }

  async fn take(&self, name: &str, from: PathBuf) -> FileState {
    let folder = self.clone();
    let name = name.to_owned();
    let taken = tokio::task::spawn_blocking(move || folder.copy_in(&name, &from)).await;
    match taken {
      Ok(Ok(state)) => state,
      Ok(Err(error)) => FileState::Failed {
        reason: format!("the file could not be kept: {error}"),
      },
      Err(error) => FileState::Failed {
        reason: format!("the file could not be kept: {error}"),
      },
    }
  }

  fn copy_in(&self, name: &str, from: &Path) -> std::io::Result<FileState> {
    let limits = self.inner.limits;
    // No file of the folder begins with a dot, so nobody takes it for one.
    let mut part = tempfile::Builder::new().prefix(".part-").tempfile_in(&self.inner.dir)?;
    let (bytes, sha256) = copy(from, part.as_file_mut(), limits.file_bytes.saturating_add(1))?;
    if bytes > limits.file_bytes {
      return Ok(FileState::Failed {
        reason: too_large(limits.file_bytes),
      });
    }
    let mut kept = self.lock();
    let others: u64 = kept
      .files
      .iter()
      .map(|file| match file.state {
        FileState::Saved { bytes, .. } => bytes,
        _ => 0,
      })
      .sum();
    if others.saturating_add(bytes) > limits.total_bytes {
      return Ok(FileState::Failed {
        reason: format!("the files together would be larger than {}", size(limits.total_bytes)),
      });
    }
    part
      .persist_noclobber(self.inner.dir.join(name))
      .map_err(|error| error.error)?;
    let state = FileState::Saved { bytes, sha256 };
    // While the lock is held, or two that finish together would both fit.
    if let Some(file) = kept.files.iter_mut().find(|file| file.name == name) {
      file.state = state.clone();
    }
    drop(kept);
    Ok(state)
  }

  fn settle(&self, name: &str, state: FileState) {
    if let Some(file) = self.lock().files.iter_mut().find(|file| file.name == name) {
      file.state = state;
    }
  }
}

fn too_large(most: u64) -> String {
  format!("the file is larger than {}", size(most))
}

fn size(bytes: u64) -> String {
  if bytes >= 1 << 20 {
    format!("{} MiB", bytes >> 20)
  } else {
    format!("{bytes} bytes")
  }
}

/// Copies at most `most` bytes, and says how many there were and their hash.
fn copy(from: &Path, to: &mut impl std::io::Write, most: u64) -> std::io::Result<(u64, String)> {
  let mut from = std::fs::File::open(from)?.take(most);
  let mut hash = Sha256::new();
  let mut buffer = vec![0; 64 * 1024];
  let mut bytes = 0;
  loop {
    let read = from.read(&mut buffer)?;
    let Some(chunk) = buffer.get(..read).filter(|chunk| !chunk.is_empty()) else {
      to.flush()?;
      return Ok((bytes, hex(&hash.finalize())));
    };
    hash.update(chunk);
    to.write_all(chunk)?;
    bytes += read as u64;
  }
}

fn hex(bytes: &[u8]) -> String {
  use std::fmt::Write as _;
  bytes.iter().fold(String::with_capacity(64), |mut hex, byte| {
    let _ = write!(hex, "{byte:02x}");
    hex
  })
}

/// The address without what can be a credential or the file itself.
fn shown_url(url: &str) -> String {
  let Ok(mut url) = url::Url::parse(url) else {
    return String::new();
  };
  if !matches!(url.scheme(), "http" | "https" | "blob") {
    return format!("{}:", url.scheme());
  }
  let _ = url.set_password(None);
  let _ = url.set_username("");
  url.set_query(None);
  url.set_fragment(None);
  url.to_string().chars().take(2048).collect()
}

/// `suggested` as the name of a file in one directory, on every system.
fn safe_name(suggested: &str) -> String {
  let last = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
  let name: String = last
    .chars()
    .filter(|character| !character.is_control() && !redirects(*character))
    .map(|character| {
      if matches!(character, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
        '_'
      } else {
        character
      }
    })
    .collect();
  let name = name
    .trim_start_matches(|character: char| character == '.' || character.is_whitespace())
    .trim_end_matches(|character: char| character == '.' || character.is_whitespace());
  if name.is_empty() {
    return "download".to_owned();
  }
  let (stem, extension) = split(name);
  let extension = if extension.len() > MAX_EXTENSION { "" } else { extension };
  let stem = if extension.is_empty() { name } else { stem };
  let device = matches!(
    stem.to_ascii_lowercase().as_str(),
    "con" | "prn" | "aux" | "nul" | "com1" | "com2" | "com3" | "com4" | "lpt1" | "lpt2" | "lpt3"
  );
  let stem = cut(stem, MAX_NAME - extension.len());
  format!("{}{stem}{extension}", if device { "_" } else { "" })
}

/// Characters that show a name in another order than it is, `fdp.exe` for
/// `exe.pdf`.
fn redirects(character: char) -> bool {
  matches!(character, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// A name as what is before its extension, and the extension with its dot.
fn split(name: &str) -> (&str, &str) {
  match name.rfind('.') {
    Some(at) if at > 0 => name.split_at(at),
    _ => (name, ""),
  }
}

/// The start of `text`, at most `bytes` long.
fn cut(text: &str, bytes: usize) -> &str {
  let mut end = bytes.min(text.len());
  while !text.is_char_boundary(end) {
    end -= 1;
  }
  text.get(..end).unwrap_or_default()
}

/// `name`, or `name (2)` and so on when a file has it, in any case, as some
/// file systems take two such for one.
fn unique(name: &str, files: &[FolderFile]) -> String {
  let taken: rustc_hash::FxHashSet<String> = files.iter().map(|file| file.name.to_lowercase()).collect();
  let (stem, extension) = split(name);
  let mut candidate = name.to_owned();
  let mut number = 2;
  while taken.contains(&candidate.to_lowercase()) {
    candidate = format!("{stem} ({number}){extension}");
    number += 1;
  }
  candidate
}

#[cfg(test)]
mod tests {
  use super::*;

  fn file(name: &str) -> FolderFile {
    FolderFile {
      name: name.to_owned(),
      url: None,
      state: FileState::Pending,
    }
  }

  #[test]
  fn no_name_leaves_the_folder_or_hides_in_it() {
    for (suggested, name) in [
      ("report.csv", "report.csv"),
      ("../../x", "x"),
      ("..\\..\\x.pdf", "x.pdf"),
      ("/etc/passwd", "passwd"),
      ("a/..", "download"),
      ("", "download"),
      (" . ", "download"),
      (".bashrc", "bashrc"),
      ("a\0b\n.csv", "ab.csv"),
      ("C:evil.txt", "C_evil.txt"),
      ("nul.txt", "_nul.txt"),
      ("invoice\u{202e}fdp.exe", "invoicefdp.exe"),
      ("Rechnung äöü.csv", "Rechnung äöü.csv"),
    ] {
      assert_eq!(safe_name(suggested), name, "{suggested:?}");
    }
  }

  #[test]
  fn a_long_name_is_cut_before_its_extension() {
    let name = safe_name(&format!("{}.csv", "ä".repeat(300)));
    assert!(name.len() <= MAX_NAME, "{}", name.len());
    assert!(name.ends_with("ä.csv"), "{name}");
  }

  #[test]
  fn two_of_one_name_both_stay() {
    let files = [file("Report.csv"), file("report (2).csv")];
    assert_eq!(unique("report.csv", &files), "report (3).csv");
    assert_eq!(unique("other.csv", &files), "other.csv");
  }

  #[test]
  fn an_address_shows_no_credentials() {
    assert_eq!(
      shown_url("https://me:secret@example.com/a.csv?token=secret#x"),
      "https://example.com/a.csv"
    );
    assert_eq!(shown_url("data:text/csv,secret"), "data:");
  }

  #[test]
  fn files_that_are_there_are_listed_and_hashed() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("given.txt"), "abc").unwrap();
    std::fs::write(dir.path().join(".hidden"), "x").unwrap();
    let folder = DownloadFolder::open(dir.path(), FolderLimits::default()).unwrap();
    let files = folder.files();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "given.txt");
    assert_eq!(
      files[0].state,
      FileState::Saved {
        bytes: 3,
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_owned()
      }
    );
    assert!(folder.path_of("given.txt").is_some());
    assert!(folder.path_of(".hidden").is_none());
  }
}
