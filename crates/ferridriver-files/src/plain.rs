//! Plain text and JSON, as they are.

use std::io::{BufReader, Read};
use std::path::Path;

use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};

use crate::ReadError;
use crate::part::Window;

const CHUNK: usize = 64 * 1024;

/// The file at `path` as UTF-8, whatever it is in: what its byte order mark
/// says, UTF-8 when all of it is that, and Windows-1252 otherwise.
pub(crate) fn decoded(path: &Path) -> std::io::Result<impl Read + use<>> {
  let encoding = encoding(path)?;
  Ok(
    encoding_rs_io::DecodeReaderBytesBuilder::new()
      .encoding(Some(encoding))
      .bom_override(true)
      .build(std::fs::File::open(path)?),
  )
}

fn encoding(path: &Path) -> std::io::Result<&'static Encoding> {
  let mut file = std::fs::File::open(path)?;
  let mut chunk = vec![0; CHUNK];
  let mut kept = 0;
  loop {
    let read = file.read(chunk.get_mut(kept..).unwrap_or_default())?;
    let have = chunk.get(..kept + read).unwrap_or_default();
    match std::str::from_utf8(have) {
      Ok(_) => kept = 0,
      // A character the chunk ends in the middle of.
      Err(error) if error.error_len().is_none() && read > 0 => {
        let whole = error.valid_up_to();
        kept = have.len() - whole;
        let end = have.len();
        chunk.copy_within(whole..end, 0);
      },
      Err(_) => return Ok(WINDOWS_1252),
    }
    if read == 0 {
      return Ok(UTF_8);
    }
  }
}

pub(crate) fn read(path: &Path, window: &mut Window) -> Result<(), ReadError> {
  let mut reader = BufReader::with_capacity(CHUNK, decoded(path)?);
  let mut chunk = vec![0; CHUNK];
  let mut kept = 0;
  loop {
    let read = reader.read(chunk.get_mut(kept..).unwrap_or_default())?;
    if read == 0 {
      return Ok(());
    }
    let have = kept + read;
    let bytes = chunk.get(..have).unwrap_or_default();
    let whole = match std::str::from_utf8(bytes) {
      Ok(_) => have,
      Err(error) => error.valid_up_to(),
    };
    let text = std::str::from_utf8(bytes.get(..whole).unwrap_or_default()).unwrap_or_default();
    if window.push(text).is_break() {
      return Ok(());
    }
    kept = have - whole;
    chunk.copy_within(whole..have, 0);
  }
}
