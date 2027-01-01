//! Comma-separated values, each row as a line of JSON: `["Seats","12"]`.

use std::io::Read as _;
use std::path::Path;

use crate::ReadError;
use crate::part::Window;
use crate::plain::decoded;

const HEAD: u64 = 64 * 1024;

/// What the first line separates its values with: whichever of these it has
/// most of outside quotes.
fn separator(head: &str) -> u8 {
  let mut quoted = false;
  let mut counts = [(b',', 0), (b';', 0), (b'\t', 0), (b'|', 0)];
  for byte in head.bytes() {
    match byte {
      b'"' => quoted = !quoted,
      b'\n' if !quoted => break,
      _ if !quoted => {
        for (separator, count) in &mut counts {
          *count += usize::from(*separator == byte);
        }
      },
      _ => {},
    }
  }
  // The first of equals, so that one column alone counts as comma-separated.
  counts
    .iter()
    .rev()
    .max_by_key(|(_, count)| *count)
    .map_or(b',', |(separator, _)| *separator)
}

pub(crate) fn read(path: &Path, from: usize, window: &mut Window) -> Result<(), ReadError> {
  let mut head = Vec::new();
  decoded(path)?.take(HEAD).read_to_end(&mut head)?;
  let mut rows = csv::ReaderBuilder::new()
    .has_headers(false)
    .flexible(true)
    .delimiter(separator(&String::from_utf8_lossy(&head)))
    .from_reader(decoded(path)?);
  let mut row = csv::StringRecord::new();
  let mut at = 0;
  while rows
    .read_record(&mut row)
    .map_err(|error| ReadError::Unreadable(error.to_string()))?
  {
    at += 1;
    // The names of the columns come first whichever row is asked for.
    if at > 1 && at < from {
      continue;
    }
    let cells: Vec<&str> = row.iter().collect();
    let line = serde_json::to_string(&cells).map_err(std::io::Error::from)?;
    if window.push(&line).is_break() || window.push_char('\n').is_break() {
      return Ok(());
    }
  }
  if from > at.max(1) {
    return Err(ReadError::OutOfRange(format!(
      "there is no row {from}: the file has {at}"
    )));
  }
  Ok(())
}
