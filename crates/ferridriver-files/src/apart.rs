//! Reads a file in a process of its own.

use std::path::Path;
use std::process::Stdio;

use tokio::io::{AsyncRead, AsyncReadExt as _};

use crate::{Limits, Part, ReadError, ReadOptions};

/// The most an answer has: every character of the longest part escaped.
const MAX_ANSWER: u64 = 16 * 1024 * 1024;

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Answer {
  Failed { error: String },
  Read(Box<Part>),
}

/// [`read`](crate::read) in a process of `program`, a `ferridriver`, that is
/// stopped when it goes over `limits`.
///
/// # Errors
///
/// Fails as [`read`](crate::read) does, and with [`ReadError::Limit`] when
/// the file needs more than `limits` allow.
pub async fn read_apart(program: &Path, path: &Path, options: &ReadOptions, limits: Limits) -> Result<Part, ReadError> {
  let mut command = tokio::process::Command::new(program);
  command.env_clear().args(["--json", "read"]);
  if let Some(kind) = options.kind {
    command.args(["--as", kind.as_str()]);
  }
  let numbers = [
    ("--from", options.from),
    ("--offset", Some(options.offset)),
    ("--max-chars", options.max_chars),
    ("--overlap", Some(options.overlap)),
  ];
  for (flag, number) in numbers {
    if let Some(number) = number {
      command.arg(flag).arg(number.to_string());
    }
  }
  command
    .arg("--max-memory")
    .arg(limits.memory_mb.to_string())
    .arg("--max-seconds")
    .arg(limits.time.as_secs().max(1).to_string())
    .arg("--")
    .arg(std::path::absolute(path)?)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);
  let mut child = command.spawn()?;
  let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
  // A little longer than it allows itself, for one that does not stop.
  let patience = limits.time + std::time::Duration::from_secs(5);
  let (answer, said, status) = tokio::time::timeout(patience, async {
    let (answer, said) = tokio::join!(all(stdout, MAX_ANSWER), all(stderr, 64 * 1024));
    (answer, said, child.wait().await)
  })
  .await
  .map_err(|_| limits.out_of_time())?;
  match serde_json::from_slice(&answer?) {
    Ok(Answer::Read(part)) => Ok(*part),
    Ok(Answer::Failed { error }) => Err(ReadError::Refused(error)),
    Err(_) => {
      let said = said?;
      let said = String::from_utf8_lossy(&said);
      if said.contains(&limits.out_of_time().to_string()) {
        return Err(limits.out_of_time());
      }
      if said.contains("memory") {
        return Err(limits.out_of_memory());
      }
      let why = if said.contains("overflowed its stack") {
        "what is in the file is nested too deep".to_owned()
      } else {
        format!("the reader ended without an answer ({})", status?)
      };
      Err(ReadError::Unreadable(why))
    },
  }
}

async fn all(stream: Option<impl AsyncRead + Unpin>, most: u64) -> std::io::Result<Vec<u8>> {
  let mut read = Vec::new();
  if let Some(stream) = stream {
    stream.take(most).read_to_end(&mut read).await?;
  }
  Ok(read)
}
