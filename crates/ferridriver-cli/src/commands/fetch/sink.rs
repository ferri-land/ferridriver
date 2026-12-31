//! Where the answers go: standard output, a file, a directory, or a file to go on with.

use std::collections::BTreeMap;
use std::io::{IsTerminal as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context as _;
use rustc_hash::FxHashSet;
use serde::Serialize;

use crate::cli::Output;
use crate::ui;

/// One thing a page answered with.
#[derive(Debug, Clone)]
pub(super) enum Content {
  Text(String),
  Json(serde_json::Value),
  Bytes(Vec<u8>),
}

/// What became of one page.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Answer {
  /// The address that was asked for.
  pub url: String,
  /// Where it led to, when that is another.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub final_url: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub status: Option<u16>,
  #[serde(skip_serializing_if = "String::is_empty")]
  pub title: String,
  /// Why there is nothing, or not what was hoped for.
  pub error: Option<Failure>,
  pub ms: u64,
  #[serde(skip)]
  pub contents: Vec<(&'static str, Content)>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct Failure {
  /// `robots`, `http`, `timeout`, `navigation`, `extract` or `browser`.
  pub kind: &'static str,
  pub message: String,
}

pub(super) enum Sink {
  /// One output of one page as it is.
  Plain { to: Option<PathBuf> },
  /// A line of JSON for each page.
  Lines,
  /// A file for each page and output, and a line of JSON for each page that names them.
  Directory {
    at: PathBuf,
    taken: Mutex<FxHashSet<String>>,
  },
  /// [`Self::Lines`], at the end of a file.
  Resumed { file: Mutex<std::fs::File> },
}

impl Sink {
  pub(super) fn directory(at: PathBuf) -> anyhow::Result<Self> {
    std::fs::create_dir_all(&at).with_context(|| format!("creating {}", at.display()))?;
    Ok(Self::Directory {
      at,
      taken: Mutex::default(),
    })
  }

  /// Go on with `path`. Answers with the pages it already has.
  pub(super) fn resumed(path: &Path) -> anyhow::Result<(Self, FxHashSet<String>)> {
    let before = match std::fs::read_to_string(path) {
      Ok(before) => before,
      Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
      Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    let done = before.lines().filter_map(already_read).collect();
    let mut file = std::fs::OpenOptions::new()
      .create(true)
      .append(true)
      .open(path)
      .with_context(|| format!("opening {}", path.display()))?;
    // A run that was stopped may have left half a line, which is not one to go on.
    if !before.is_empty() && !before.ends_with('\n') {
      file.write_all(b"\n")?;
    }
    Ok((Self::Resumed { file: Mutex::new(file) }, done))
  }

  pub(super) fn write(&self, answer: &Answer) -> anyhow::Result<()> {
    match self {
      Self::Plain { to } => plain(answer, to.as_deref()),
      Self::Lines => {
        let line = line(answer)?;
        ui::stdoutln!("{line}");
        std::io::stdout().flush().context("writing to standard output")
      },
      Self::Resumed { file } => {
        let line = line(answer)?;
        let mut file = file.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        file
          .write_all(format!("{line}\n").as_bytes())
          .context("writing the answers")
      },
      Self::Directory { at, taken } => {
        let mut name = file_name(&answer.url);
        {
          let mut taken = taken.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
          let base = name.clone();
          let mut copy = 2;
          // Two addresses may differ only in what a file name cannot have, or in case.
          while !taken.insert(name.to_lowercase()) {
            name = format!("{base}-{copy}");
            copy += 1;
          }
        }
        let mut files = BTreeMap::new();
        for (what, content) in &answer.contents {
          let path = at.join(format!("{name}.{}", extension(what)));
          std::fs::write(&path, bytes(content)?).with_context(|| format!("writing {}", path.display()))?;
          files.insert(*what, path);
        }
        let mut line = serde_json::to_value(answer)?;
        line["files"] = serde_json::to_value(files)?;
        ui::stdoutln!("{line}");
        Ok(())
      },
    }
  }
}

fn already_read(line: &str) -> Option<String> {
  let answer: serde_json::Value = serde_json::from_str(line).ok()?;
  let failed = answer.get("error").is_some_and(|error| !error.is_null());
  let url = answer.get("url")?.as_str()?;
  (!failed).then(|| url.to_owned())
}

fn line(answer: &Answer) -> anyhow::Result<String> {
  use base64::Engine as _;
  let mut line = serde_json::to_value(answer)?;
  for (what, content) in &answer.contents {
    line[*what] = match content {
      Content::Text(text) => text.as_str().into(),
      Content::Json(value) => value.clone(),
      Content::Bytes(bytes) => base64::engine::general_purpose::STANDARD.encode(bytes).into(),
    };
  }
  Ok(line.to_string())
}

fn bytes(content: &Content) -> anyhow::Result<Vec<u8>> {
  Ok(match content {
    Content::Text(text) if text.is_empty() || text.ends_with('\n') => text.clone().into_bytes(),
    Content::Text(text) => format!("{text}\n").into_bytes(),
    Content::Json(value) => format!("{}\n", serde_json::to_string_pretty(value)?).into_bytes(),
    Content::Bytes(bytes) => bytes.clone(),
  })
}

fn plain(answer: &Answer, to: Option<&Path>) -> anyhow::Result<()> {
  let Some((_, content)) = answer.contents.first() else {
    return Ok(());
  };
  if let Some(path) = to {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
      std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    return std::fs::write(path, bytes(content)?).with_context(|| format!("writing {}", path.display()));
  }
  let mut out = bytes(content)?;
  match content {
    Content::Bytes(_) if std::io::stdout().is_terminal() => {
      return Err(crate::error::usage(
        "that is a file, not text for a terminal: name one with -o",
      ));
    },
    // An agent that reads this reads a stranger's words.
    Content::Text(text) if ui::read_by_agent() => {
      let url = answer.final_url.as_deref().unwrap_or(&answer.url);
      out = format!("{}\n", ferridriver_mcp::server::wrap_untrusted_content(url, text)).into_bytes();
    },
    _ => {},
  }
  let mut stdout = std::io::stdout().lock();
  match stdout.write_all(&out).and_then(|()| stdout.flush()) {
    // Whoever was reading has read enough.
    Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => Err(error).context("writing to standard output"),
    _ => Ok(()),
  }
}

/// The names of the outputs in a line of JSON.
pub(super) fn name_of(output: Output) -> &'static str {
  match output {
    Output::Markdown => "markdown",
    Output::Text => "text",
    Output::Html => "html",
    Output::Links => "links",
    Output::Images => "images",
    Output::Tables => "tables",
    Output::Csv => "csv",
    Output::Metadata => "metadata",
    Output::Forms => "forms",
    Output::Aria => "aria",
    Output::Pdf => "pdf",
    Output::Screenshot => "screenshot",
  }
}

fn extension(what: &str) -> &'static str {
  match what {
    "markdown" => "md",
    "text" => "txt",
    "html" => "html",
    "csv" => "csv",
    "aria" => "aria.yml",
    "pdf" => "pdf",
    "screenshot" => "png",
    "links" => "links.json",
    "images" => "images.json",
    "tables" => "tables.json",
    "metadata" => "metadata.json",
    "forms" => "forms.json",
    _ => "json",
  }
}

/// `https://example.com/a/b?c=1` as `example.com-a-b-c-1`.
fn file_name(url: &str) -> String {
  let after = url.split_once("://").map_or(url, |(_, rest)| rest);
  let mut name = String::new();
  for c in after.chars().take(150) {
    if c.is_alphanumeric() || c == '.' || c == '_' {
      name.push(c);
    } else if !name.ends_with('-') {
      name.push('-');
    }
  }
  let name = name.trim_matches(['-', '.']);
  if name.is_empty() {
    "page".to_owned()
  } else {
    name.to_owned()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn answer(url: &str) -> Answer {
    Answer {
      url: url.to_owned(),
      final_url: None,
      status: Some(200),
      title: "T".to_owned(),
      error: None,
      ms: 5,
      contents: vec![
        ("markdown", Content::Text("# A".to_owned())),
        ("pdf", Content::Bytes(b"%PDF".to_vec())),
      ],
    }
  }

  #[test]
  fn a_line_has_everything_and_bytes_as_base64() -> anyhow::Result<()> {
    let line: serde_json::Value = serde_json::from_str(&line(&answer("https://example.com/"))?)?;
    assert_eq!(line["markdown"], "# A");
    assert_eq!(line["pdf"], "JVBERg==");
    assert_eq!(line["error"], serde_json::Value::Null);
    Ok(())
  }

  #[test]
  fn a_directory_never_writes_one_page_over_another() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let sink = Sink::directory(dir.path().join("out"))?;
    for url in [
      "https://example.com/A?x",
      "https://example.com/a/x",
      "https://example.com/../../etc",
    ] {
      sink.write(&answer(url))?;
    }
    let mut names: Vec<_> = std::fs::read_dir(dir.path().join("out"))?
      .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
      .collect::<Result<_, _>>()?;
    names.sort();
    assert_eq!(
      names,
      [
        "example.com-..-..-etc.md",
        "example.com-..-..-etc.pdf",
        "example.com-A-x.md",
        "example.com-A-x.pdf",
        "example.com-a-x-2.md",
        "example.com-a-x-2.pdf"
      ]
    );
    Ok(())
  }

  #[test]
  fn going_on_leaves_out_what_was_read_and_asks_again_for_what_failed() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pages.jsonl");
    let (sink, done) = Sink::resumed(&path)?;
    assert!(done.is_empty());
    sink.write(&answer("https://example.com/1"))?;
    let mut failed = answer("https://example.com/2");
    failed.error = Some(Failure {
      kind: "timeout",
      message: "late".to_owned(),
    });
    sink.write(&failed)?;
    drop(sink);
    std::fs::OpenOptions::new()
      .append(true)
      .open(&path)?
      .write_all(b"{\"url\":\"https://exa")?;

    let (sink, done) = Sink::resumed(&path)?;
    assert_eq!(done.into_iter().collect::<Vec<_>>(), ["https://example.com/1"]);
    sink.write(&answer("https://example.com/2"))?;
    let (_, done) = Sink::resumed(&path)?;
    assert_eq!(done.len(), 2);
    Ok(())
  }
}
