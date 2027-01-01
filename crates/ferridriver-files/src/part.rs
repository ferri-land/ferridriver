//! One part of a text that is made as it is read, so that a part costs what
//! it is long and not what the file is long.

use std::ops::ControlFlow;

use serde::{Deserialize, Serialize};

use crate::Kind;

/// Characters of a part when no other number is asked for.
const DEFAULT_CHARS: usize = 32_000;
/// The most characters a part has.
const MAX_CHARS: usize = 1_000_000;

/// Which part of a file to read.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReadOptions {
  /// Read it as this, whatever it looks like.
  pub kind: Option<Kind>,
  /// The page of a PDF, or the row of a CSV, to begin at. The first is 1.
  pub from: Option<usize>,
  /// Characters to skip, counted from there.
  pub offset: usize,
  /// The most characters of text, 32,000 unless said.
  pub max_chars: Option<usize>,
  /// Characters to show of what is on either side of the part, so that
  /// something the cut goes through can still be recognized.
  pub overlap: usize,
}

/// A part of a file's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
  pub kind: Kind,
  /// The size of the file in bytes.
  pub bytes: u64,
  /// The pages of a PDF.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub pages: Option<usize>,
  pub text: String,
  /// Where to go on, when this is not the end.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub next: Option<Next>,
  /// What comes right before the part, as far as `overlap` asked for it.
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub before: String,
  /// What comes right after it.
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub after: String,
}

/// The options that read the part after one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Next {
  pub from: usize,
  pub offset: usize,
}

/// Takes all of a text and keeps the part asked for.
pub(crate) struct Window {
  before_from: usize,
  start: usize,
  end: usize,
  after_to: usize,
  seen: usize,
  before: String,
  text: String,
  after: String,
}

impl Window {
  pub(crate) fn new(options: &ReadOptions) -> Self {
    let start = options.offset;
    let end = start.saturating_add(options.max_chars.unwrap_or(DEFAULT_CHARS).clamp(1, MAX_CHARS));
    let overlap = options.overlap.min(MAX_CHARS);
    Self {
      before_from: start.saturating_sub(overlap),
      start,
      end,
      // One more than the part has, which is how its end is told from the file's.
      after_to: end.saturating_add(overlap.max(1)),
      seen: 0,
      before: String::new(),
      text: String::new(),
      after: String::new(),
    }
  }

  pub(crate) fn is_empty(&self) -> bool {
    self.seen == 0
  }

  /// Breaks once nothing that follows can matter.
  pub(crate) fn push(&mut self, text: &str) -> ControlFlow<()> {
    for character in text.chars() {
      self.push_char(character)?;
    }
    ControlFlow::Continue(())
  }

  pub(crate) fn push_char(&mut self, character: char) -> ControlFlow<()> {
    let at = self.seen;
    if at >= self.after_to {
      return ControlFlow::Break(());
    }
    self.seen += 1;
    if at >= self.end {
      self.after.push(character);
    } else if at >= self.start {
      self.text.push(character);
    } else if at >= self.before_from {
      self.before.push(character);
    }
    ControlFlow::Continue(())
  }

  pub(crate) fn into_part(mut self, kind: Kind, bytes: u64, pages: Option<usize>, from: usize) -> Part {
    let more = self.seen > self.end;
    if self.after_to - self.end <= 1 && self.before_from == self.start {
      self.after.clear();
    }
    Part {
      kind,
      bytes,
      pages,
      text: self.text,
      next: more.then_some(Next { from, offset: self.end }),
      before: self.before,
      after: self.after,
    }
  }
}
