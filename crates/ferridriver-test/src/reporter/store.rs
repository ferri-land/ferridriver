//! Attachments kept in files beside a report, so the two can go elsewhere
//! together.

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use rustc_hash::FxHashSet;
use sha2::{Digest as _, Sha256};

use crate::model::{Attachment, AttachmentBody};

/// How much of its digest a file is named by.
const NAME_BYTES: usize = 20;

/// The directory of the attachments of a report: `report-data` beside
/// `report.html`.
#[derive(Debug, Clone)]
pub struct Store {
  directory: PathBuf,
  /// What the report puts before the names in it.
  base: String,
  kept: FxHashSet<String>,
}

impl Store {
  /// The one of the report at `report`, which looks for it at `base`: a URL,
  /// if attachments are uploaded somewhere else.
  #[must_use]
  pub fn beside(report: &Path, base: Option<String>) -> Self {
    let stem = report.file_stem().unwrap_or_default().to_string_lossy();
    let name = format!("{stem}-data");
    let mut base = base.unwrap_or_else(|| name.clone());
    if !base.ends_with('/') {
      base.push('/');
    }
    Self {
      directory: report.with_file_name(name),
      base,
      kept: FxHashSet::default(),
    }
  }

  /// Keep what `attachment` holds, once however often it is attached, and say
  /// where. `None` if it cannot be read or written.
  pub fn keep(&mut self, attachment: &Attachment) -> Option<String> {
    let digest = match &attachment.body {
      AttachmentBody::Bytes(bytes) => Sha256::digest(bytes).to_vec(),
      AttachmentBody::Path(path) => digest_of(path).ok()?,
    };
    let mut name = String::new();
    for byte in digest.iter().take(NAME_BYTES) {
      let _ = write!(name, "{byte:02x}");
    }
    name.push('.');
    name += extension(attachment);
    let file = self.directory.join(&name);
    if !file.exists() {
      let written = std::fs::create_dir_all(&self.directory).and_then(|()| match &attachment.body {
        AttachmentBody::Path(path) => std::fs::copy(path, &file).map(|_| ()),
        AttachmentBody::Bytes(bytes) => std::fs::write(&file, bytes),
      });
      if let Err(error) = written {
        tracing::warn!("an attachment was not kept at {}: {error}", file.display());
        return None;
      }
    }
    let url = format!("{}{name}", self.base);
    self.kept.insert(name);
    Some(url)
  }

  /// Take out what the report of an earlier run left there.
  pub fn sweep(&self) {
    let Ok(files) = std::fs::read_dir(&self.directory) else {
      return;
    };
    for file in files.flatten() {
      let name = file.file_name();
      let name = name.to_string_lossy();
      let digest = name.split('.').next().unwrap_or_default();
      let ours = digest.len() == NAME_BYTES * 2 && digest.chars().all(|c| c.is_ascii_hexdigit());
      if ours && !self.kept.contains(&*name) {
        let _ = std::fs::remove_file(file.path());
      }
    }
  }
}

/// Read in pieces: a video or a trace may be large.
fn digest_of(path: &Path) -> std::io::Result<Vec<u8>> {
  let mut file = std::fs::File::open(path)?;
  let mut digest = Sha256::new();
  let mut piece = vec![0; 64 * 1024];
  loop {
    let read = file.read(&mut piece)?;
    if read == 0 {
      return Ok(digest.finalize().to_vec());
    }
    digest.update(&piece[..read]);
  }
}

fn extension(attachment: &Attachment) -> &str {
  let named = match &attachment.body {
    AttachmentBody::Path(path) => path.extension().and_then(|extension| extension.to_str()),
    AttachmentBody::Bytes(_) => Path::new(&attachment.name)
      .extension()
      .and_then(|extension| extension.to_str()),
  };
  match (named, attachment.content_type.as_str()) {
    (Some(named), _) if named.chars().all(|c| c.is_ascii_alphanumeric()) => named,
    (_, "image/png") => "png",
    (_, "image/jpeg") => "jpg",
    (_, "image/svg+xml") => "svg",
    (_, "video/webm") => "webm",
    (_, "video/mp4") => "mp4",
    (_, "application/pdf") => "pdf",
    (_, "application/zip") => "zip",
    (_, media) if media.starts_with("text/") => "txt",
    _ => "bin",
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn what_is_attached_twice_is_kept_once_and_what_is_not_goes() {
    let dir = tempfile::tempdir().expect("a directory");
    let report = dir.path().join("report.html");
    let of = |body: AttachmentBody| Attachment {
      name: "shot".into(),
      content_type: "image/png".into(),
      body,
      step_id: None,
    };
    let source = dir.path().join("a.png");
    std::fs::write(&source, "picture").expect("a file");

    let mut store = Store::beside(&report, None);
    let url = store.keep(&of(AttachmentBody::Path(source))).expect("where it is");
    assert_eq!(
      store.keep(&of(AttachmentBody::Bytes(b"picture".to_vec()))).as_ref(),
      Some(&url)
    );
    assert!(url.starts_with("report-data/"), "{url}");
    assert_eq!(std::fs::read(dir.path().join(&url)).expect("the file"), b"picture");
    let own = dir.path().join("report-data/notes.txt");
    std::fs::write(&own, "mine").expect("a file");

    let mut next = Store::beside(&report, Some("https://example.com/kept".into()));
    let other = next
      .keep(&of(AttachmentBody::Bytes(b"other".to_vec())))
      .expect("where it is");
    assert!(other.starts_with("https://example.com/kept/"), "{other}");
    next.sweep();
    assert!(!dir.path().join(&url).exists(), "what the last report kept is gone");
    assert!(own.exists(), "what is not a report's stays");
  }
}
