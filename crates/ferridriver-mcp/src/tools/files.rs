//! The files of a session: what its browser downloaded, and what was there
//! from the start.

use std::path::PathBuf;

use ferridriver::download_folder::{DownloadFolder, FileState, FolderFile};
use ferridriver_files::{Kind, Limits, Part, ReadOptions, read_apart};
use rmcp::{
  ErrorData,
  handler::server::wrapper::Parameters,
  model::{CallToolResult, ContentBlock},
  tool, tool_router,
};
use serde_json::json;

use crate::params::{FileKind, ReadFileParams};
use crate::server::McpServer;

/// Characters read on either side of a part to find a secret it cuts.
const SECRET_OVERLAP: usize = 1024;

/// What [`McpServer::with_files`] sets up.
pub(crate) struct Files {
  pub(crate) folder: DownloadFolder,
  /// The directory as it was configured, which a script can name it by.
  pub(crate) dir: PathBuf,
  /// The program that reads a file.
  pub(crate) reader: PathBuf,
}

impl McpServer {
  fn session_files(&self) -> Result<&Files, ErrorData> {
    self
      .files
      .as_deref()
      .ok_or_else(|| Self::err("this server keeps no files"))
  }

  /// `part` without secrets, also without the pieces of those that its edges
  /// cut in two.
  fn redact_part(&self, part: &mut Part) {
    redact_part(part, &|text| self.redact_str(text));
  }
}

fn redact_part(part: &mut Part, redact: &dyn Fn(&str) -> String) {
  let start = part.before.len();
  let end = start + part.text.len();
  let whole = format!("{}{}{}", part.before, part.text, part.after);
  let without = redact(&whole);
  let whole = whole.as_str();
  let safe = |at: &usize| {
    whole.is_char_boundary(*at) && {
      let (before, after) = whole.split_at(*at);
      redact(before) + &redact(after) == without
    }
  };
  let down_from = |edge: usize| (0..=edge).rev().find(safe).unwrap_or(0);
  let up_from = |edge: usize| (edge..=whole.len()).find(safe).unwrap_or(whole.len());
  let between = |from: usize, to: usize| whole.get(from..to).map_or_default(redact);
  let (before, after) = (down_from(start), up_from(end));
  let text = between(up_from(start), down_from(end));
  (part.before, part.text, part.after) = (between(0, before), text, between(after, whole.len()));
}

#[tool_router(router = files_router, vis = "pub")]
impl McpServer {
  #[tool(
    name = "list_files",
    title = "List Files",
    description = "List the files of this session: what it was given, and everything the browser \
    downloaded, which is kept without a script waiting for it. Each has a name, the state of its \
    download (`pending`, `saved`, or `failed` with the reason), its size and SHA-256, and the path a \
    script gives to `setInputFiles`.",
    annotations(read_only_hint = true, open_world_hint = false)
  )]
  async fn list_files(&self) -> Result<CallToolResult, ErrorData> {
    let files = self.session_files()?;
    let listed: Vec<serde_json::Value> = files
      .folder
      .files()
      .iter()
      .map(|file| describe(files, file))
      .collect::<Result<_, _>>()
      .map_err(Self::err)?;
    let mut value = json!({ "files": listed });
    if files.folder.unlisted() > 0 {
      value["refusedToo"] = json!(files.folder.unlisted());
    }
    self.redact_json(&mut value);
    let text = self.frame_untrusted_text("files:", &value.to_string());
    let mut result = CallToolResult::success(vec![ContentBlock::text(text)]);
    result.structured_content = Some(value);
    Ok(result)
  }

  #[tool(
    name = "read_file",
    title = "Read File",
    description = "Read the text of one of this session's files: a PDF page by page, a CSV as one JSON \
    array for each row, JSON and plain text as they are. What does not fit `max_chars` is left for the \
    next call, which the answer spells out.",
    annotations(read_only_hint = true, open_world_hint = false)
  )]
  async fn read_file(&self, Parameters(p): Parameters<ReadFileParams>) -> Result<CallToolResult, ErrorData> {
    let files = self.session_files()?;
    let all = files.folder.files();
    let Some(file) = all.iter().find(|file| file.name == p.name) else {
      return Err(Self::err(format!(
        "there is no file called '{}': see `list_files`",
        p.name
      )));
    };
    let path = match &file.state {
      FileState::Saved { .. } => files.folder.dir().join(&file.name),
      FileState::Pending => {
        return Err(Self::err(format!("'{}' is still downloading", p.name)));
      },
      FileState::Failed { reason } => return Err(Self::err(format!("'{}' is not there: {reason}", p.name))),
    };
    let asked_overlap = p.overlap.unwrap_or(0);
    let options = ReadOptions {
      kind: p.r#as.map(|kind| match kind {
        FileKind::Pdf => Kind::Pdf,
        FileKind::Csv => Kind::Csv,
        FileKind::Json => Kind::Json,
        FileKind::Text => Kind::Text,
      }),
      from: p.from,
      offset: p.offset.unwrap_or(0),
      max_chars: p.max_chars,
      overlap: asked_overlap.max(SECRET_OVERLAP),
    };
    let mut part = read_apart(&files.reader, &path, &options, Limits::default())
      .await
      .map_err(Self::err)?;
    self.redact_part(&mut part);
    if asked_overlap == 0 {
      part.before.clear();
      part.after.clear();
    }

    let pages = part.pages.map_or_default(|pages| format!(", {pages} pages"));
    let rest = part.next.map_or_else(String::new, |next| {
      format!(
        "\nThere is more: call `read_file` with from: {}, offset: {}.",
        next.from, next.offset
      )
    });
    let origin = file.url.as_deref().unwrap_or("file:");
    let text = format!(
      "{} bytes{pages}\n{}{rest}",
      part.bytes,
      self.frame_untrusted_text(origin, &part.text)
    );
    let mut result = CallToolResult::success(vec![self.text(text)]);
    result.structured_content = Some(serde_json::to_value(&part).map_err(Self::err)?);
    Ok(result)
  }
}

fn describe(files: &Files, file: &FolderFile) -> serde_json::Result<serde_json::Value> {
  let mut value = serde_json::to_value(file)?;
  if matches!(file.state, FileState::Saved { .. }) {
    value["path"] = json!(files.dir.join(&file.name));
  }
  Ok(value)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn no_cut_leaves_a_piece_of_a_secret() {
    let hidden = "pa55wörd";
    let whole = format!("one {hidden} two {hidden}{hidden}.");
    let redact = |text: &str| text.replace(hidden, "*");
    let cuts: Vec<usize> = (0..=whole.len()).filter(|at| whole.is_char_boundary(*at)).collect();
    for from in &cuts {
      for to in cuts.iter().filter(|to| *to >= from) {
        let (head, after) = whole.split_at(*to);
        let (before, text) = head.split_at(*from);
        let mut part = Part {
          kind: Kind::Text,
          bytes: 0,
          pages: None,
          text: text.to_owned(),
          next: None,
          before: before.to_owned(),
          after: after.to_owned(),
        };
        redact_part(&mut part, &redact);
        for left in [&part.before, &part.text, &part.after] {
          let words: String = left.chars().filter(|c| !"one two*.".contains(*c)).collect();
          assert_eq!(words, "", "{from}..{to}: {part:?}");
        }
      }
    }
  }
}
