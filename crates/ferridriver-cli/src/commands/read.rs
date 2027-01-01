//! `ferridriver read` — the text of a file, in parts.

use anyhow::Context as _;
use ferridriver_files::{Kind, Limits, ReadOptions};

use crate::{cli, ui};

pub(crate) fn run(args: &cli::ReadArgs) -> anyhow::Result<()> {
  let kind = args.kind.as_deref().map(|kind| match kind {
    "pdf" => Kind::Pdf,
    "csv" => Kind::Csv,
    "json" => Kind::Json,
    _ => Kind::Text,
  });
  let options = ReadOptions {
    kind,
    from: args.from,
    offset: args.offset,
    max_chars: args.max_chars,
    overlap: args.overlap,
  };
  ferridriver_files::confine(Limits {
    memory_mb: args.max_memory,
    time: std::time::Duration::from_secs(args.max_seconds),
  })
  .context("could not limit what reading may take")?;
  let part = ferridriver_files::read(&args.file, &options)?;
  if ui::json() {
    ui::stdoutln!("{}", serde_json::to_string(&part)?);
    return Ok(());
  }
  ui::stdoutln!("{}", part.text.trim_end_matches('\n'));
  if let Some(next) = part.next {
    ui::note(&format!("goes on with --from {} --offset {}", next.from, next.offset));
  }
  Ok(())
}
