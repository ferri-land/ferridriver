//! Files made to exhaust whoever reads them, read by the process that is
//! there for it.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ferridriver_files::{Limits, Part, ReadError, ReadOptions, read_apart};

#[path = "../../ferridriver-files/src/tests/pdf.rs"]
mod pdf;

const LIMITS: Limits = Limits {
  memory_mb: 256,
  time: Duration::from_secs(3),
};

fn program() -> PathBuf {
  std::env::var_os("FERRIDRIVER_BIN").map_or_else(|| env!("CARGO_BIN_EXE_ferridriver").into(), PathBuf::from)
}

async fn read(name: &str, bytes: &[u8]) -> anyhow::Result<Result<Part, ReadError>> {
  let dir = tempfile::tempdir()?;
  let path = dir.path().join(name);
  std::fs::write(&path, bytes)?;
  Ok(read_apart(&program(), &path, &ReadOptions::default(), LIMITS).await)
}

#[tokio::test]
async fn a_file_is_read_as_if_it_were_read_here() -> anyhow::Result<()> {
  let file = pdf::pages(&["BT /F 12 Tf 72 700 Td (Total 12) Tj ET"])?;
  let part = read("a.pdf", &file).await??;
  assert_eq!(part.text, "--- page 1 of 1 ---\nTotal 12\n");

  let error = read("a.xlsx", b"PK\x03\x04").await?.unwrap_err().to_string();
  assert_eq!(
    error,
    "no text can be read from this file: it holds a ZIP archive, as XLSX and DOCX files do"
  );
  let error = read_apart(&program(), Path::new("/nowhere/a.txt"), &ReadOptions::default(), LIMITS)
    .await
    .unwrap_err();
  assert!(matches!(error, ReadError::Refused(_)), "{error}");
  Ok(())
}

#[tokio::test]
async fn a_pdf_that_unpacks_to_gigabytes_ends_its_own_process() -> anyhow::Result<()> {
  // A kilobyte for each megabyte, of operators that draw nothing.
  let content = vec![b' '; 600 << 20];
  let file = pdf::pages(&[content])?;
  assert!(file.len() < 1 << 20, "{} bytes", file.len());
  let error = read("bomb.pdf", &file).await?.unwrap_err();
  assert!(matches!(error, ReadError::Limit(_)), "{error}");
  assert!(error.to_string().contains("256 MiB"), "{error}");
  Ok(())
}

#[tokio::test]
async fn a_pdf_that_never_ends_is_stopped() -> anyhow::Result<()> {
  let started = Instant::now();
  let error = read("doubling.pdf", &pdf::doubling(40)?).await?.unwrap_err();
  assert!(matches!(error, ReadError::Limit(_)), "{error}");
  assert!(error.to_string().contains("3 s"), "{error}");
  assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
  Ok(())
}
