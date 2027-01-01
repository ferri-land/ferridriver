//! `ferridriver read` arguments.

use std::path::PathBuf;

use clap::Args;

#[derive(Args, Debug)]
pub(crate) struct ReadArgs {
  /// The file to read.
  #[arg(value_name = "FILE")]
  pub file: PathBuf,

  /// Read it as this, whatever it looks like.
  #[arg(long = "as", value_name = "KIND", value_parser = ["pdf", "csv", "json", "text"])]
  pub kind: Option<String>,

  /// The page of a PDF, or the row of a CSV, to begin at. The first is 1.
  #[arg(long, value_name = "N")]
  pub from: Option<usize>,

  /// Characters to skip, counted from there.
  #[arg(long, value_name = "N", default_value_t = 0)]
  pub offset: usize,

  /// The most characters to answer with, 32000 unless said and 1000000 at most.
  #[arg(long, value_name = "N")]
  pub max_chars: Option<usize>,

  /// With `--json`, also the characters on either side of the part, as `before` and `after`.
  #[arg(long, value_name = "N", default_value_t = 0)]
  pub overlap: usize,

  /// Memory the command may take, in MiB.
  #[arg(long, value_name = "MIB", default_value_t = 512, help_heading = "Limits")]
  pub max_memory: u64,

  /// Seconds the command may take.
  #[arg(long, value_name = "SECONDS", default_value_t = 20, help_heading = "Limits")]
  pub max_seconds: u64,
}
