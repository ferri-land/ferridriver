//! What a file is, by what is in it and then by its name.

use std::io::Read as _;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ReadError;

/// Bytes at the start of a file that decide what it is.
const HEAD: u64 = 8 * 1024;

/// A kind of file that text is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
  Pdf,
  /// Values separated by commas, semicolons, tabs or bars.
  Csv,
  Json,
  Text,
}

impl Kind {
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Pdf => "pdf",
      Self::Csv => "csv",
      Self::Json => "json",
      Self::Text => "text",
    }
  }

  /// What the file at `path` is.
  ///
  /// # Errors
  ///
  /// Fails when it cannot be opened or is not text.
  pub fn of(path: &Path) -> Result<Self, ReadError> {
    let mut head = Vec::new();
    std::fs::File::open(path)?.take(HEAD).read_to_end(&mut head)?;
    // Some writers put a few bytes before the header, and readers allow it.
    if head.windows(5).take(1024).any(|bytes| bytes == b"%PDF-") {
      return Ok(Self::Pdf);
    }
    let marked = encoding_rs::Encoding::for_bom(&head).is_some();
    let binary = known(&head).or_else(|| (!marked && head.contains(&0)).then_some("binary data"));
    if let Some(what) = binary {
      return Err(ReadError::Unreadable(format!("it holds {what}")));
    }
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or("");
    Ok(match extension.to_ascii_lowercase().as_str() {
      "csv" | "tsv" => Self::Csv,
      "json" => Self::Json,
      _ => Self::Text,
    })
  }
}

/// What is no text, by the bytes it begins with.
fn known(head: &[u8]) -> Option<&'static str> {
  match head {
    [b'P', b'K', 3, 4, ..] => Some("a ZIP archive, as XLSX and DOCX files do"),
    [0xd0, 0xcf, 0x11, 0xe0, ..] => Some("an old Office document"),
    [0x89, b'P', b'N', b'G', ..] | [0xff, 0xd8, 0xff, ..] => Some("a picture"),
    _ => None,
  }
}
