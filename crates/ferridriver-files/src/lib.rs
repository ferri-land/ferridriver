//! Text out of a file, for a program or a model to read.
//!
//! A PDF is read page by page, comma-separated values row by row, JSON and
//! plain text as they are. A file longer than what was asked for comes in
//! parts: each [`Part`] says where the next one starts.
//!
//! Files come from anywhere, and a few kilobytes can unpack to gigabytes, so
//! [`read_apart`] reads in a process of its own that [`confine`] holds to
//! [`Limits`]. [`read`] alone has no limit but the size of a part.

mod apart;
mod delimited;
mod kind;
mod limits;
mod part;
mod pdf;
mod plain;
#[cfg(test)]
mod tests;

use std::path::Path;

pub use apart::read_apart;
pub use kind::Kind;
pub use limits::{Limits, confine};
pub use part::{Next, Part, ReadOptions};

/// Why a file was not read.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
  #[error("{0}")]
  Io(#[from] std::io::Error),
  /// The bytes are no kind of file that text is read from.
  #[error("no text can be read from this file: {0}")]
  Unreadable(String),
  /// There is no such page or row.
  #[error("{0}")]
  OutOfRange(String),
  /// The process that read it says why not.
  #[error("{0}")]
  Refused(String),
  /// It took more than [`Limits`] allow.
  #[error("{0}")]
  Limit(String),
}

/// The part of the file at `path` that `options` ask for.
///
/// # Errors
///
/// Fails when the file cannot be opened, when it has no text to read, or when
/// it has no such page.
pub fn read(path: &Path, options: &ReadOptions) -> Result<Part, ReadError> {
  let kind = match options.kind {
    Some(kind) => kind,
    None => Kind::of(path)?,
  };
  let from = options.from.unwrap_or(1).max(1);
  let mut window = part::Window::new(options);
  let pages = match kind {
    Kind::Pdf => Some(pdf::read(path, from, &mut window)?),
    Kind::Csv => {
      delimited::read(path, from, &mut window)?;
      None
    },
    Kind::Json | Kind::Text => {
      plain::read(path, &mut window)?;
      None
    },
  };
  Ok(window.into_part(kind, std::fs::metadata(path)?.len(), pages, from))
}
