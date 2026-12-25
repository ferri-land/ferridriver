//! Which attachments a Cucumber report carries, and where it keeps them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::model::{Attachment, AttachmentBody};
use crate::reporter::base::{bool_option, str_option};

/// `playwright-bdd`'s `skipAttachments`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Skip {
  #[default]
  None,
  All,
  /// Those of these media types.
  Types(Vec<String>),
}

impl Skip {
  #[must_use]
  pub fn of(option: Option<&Value>) -> Self {
    match option {
      Some(Value::Bool(true)) => Self::All,
      Some(Value::Array(types)) => {
        let types = types.iter().filter_map(Value::as_str);
        Self::Types(types.map(str::to_string).collect())
      },
      _ => Self::None,
    }
  }

  #[must_use]
  pub fn skips(&self, attachment: &Attachment) -> bool {
    // The prompt that goes with a failure is written for a model to read.
    attachment.name == "error-context"
      || match self {
        Self::None => false,
        Self::All => true,
        Self::Types(types) => types.contains(&attachment.content_type),
      }
  }
}

/// Keeps attachments in files of their own beside the report.
#[derive(Debug, Clone)]
struct Store {
  directory: PathBuf,
  /// What the report puts before their names.
  base: String,
}

#[derive(Debug, Clone, Default)]
pub struct Attachments {
  skip: Skip,
  store: Option<Store>,
}

impl Attachments {
  /// As the options of a report at `report` want it: `skipAttachments`,
  /// `externalAttachments` and `attachmentsBaseURL`.
  #[must_use]
  pub fn configured(name: &str, options: &BTreeMap<String, Value>, report: &Path) -> Self {
    let store = bool_option(options, name, "externalAttachments").then(|| Store {
      directory: report.with_file_name("data"),
      base: str_option(options, "attachmentsBaseURL").unwrap_or_else(|| "data/".to_string()),
    });
    Self {
      skip: Skip::of(options.get("skipAttachments")),
      store,
    }
  }

  /// The `body` of the message of `attachment` and how it is written, `None`
  /// where the report leaves it out.
  #[must_use]
  pub fn message(&self, attachment: &Attachment) -> Option<Value> {
    if self.skip.skips(attachment) {
      return None;
    }
    let read;
    let bytes = match &attachment.body {
      AttachmentBody::Bytes(bytes) => bytes,
      AttachmentBody::Path(path) => {
        read = std::fs::read(path).ok()?;
        &read
      },
    };
    let media_type = attachment.content_type.as_str();
    let textual = media_type.starts_with("text/") || media_type.contains("json") || media_type.contains("xml");
    let mut message = match (std::str::from_utf8(bytes), &self.store) {
      (Ok(text), _) if textual => json!({ "body": text, "contentEncoding": "IDENTITY" }),
      (_, Some(store)) => json!({
        "body": "",
        "contentEncoding": "IDENTITY",
        "url": store.keep(attachment, bytes)?,
      }),
      _ => json!({
        "body": base64::engine::general_purpose::STANDARD.encode(bytes),
        "contentEncoding": "BASE64",
      }),
    };
    message["mediaType"] = json!(media_type);
    // Any other name says what it is, not what to save it as.
    if attachment.name.contains('.') {
      message["fileName"] = json!(attachment.name);
    }
    Some(message)
  }
}

impl Store {
  /// Write `bytes` once, however often they are attached, and say where.
  fn keep(&self, attachment: &Attachment, bytes: &[u8]) -> Option<String> {
    use std::fmt::Write as _;
    let mut name = String::new();
    for byte in Sha256::digest(bytes).iter().take(20) {
      let _ = write!(name, "{byte:02x}");
    }
    name.push('.');
    name += extension(attachment);
    let path = self.directory.join(&name);
    if !path.exists()
      && let Err(error) = std::fs::create_dir_all(&self.directory).and_then(|()| std::fs::write(&path, bytes))
    {
      tracing::warn!("an attachment was not kept at {}: {error}", path.display());
      return None;
    }
    let slash = if self.base.ends_with('/') { "" } else { "/" };
    Some(format!("{}{slash}{name}", self.base))
  }
}

fn extension(attachment: &Attachment) -> &str {
  let named = match &attachment.body {
    AttachmentBody::Path(path) => path.extension().and_then(|extension| extension.to_str()),
    AttachmentBody::Bytes(_) => Path::new(&attachment.name)
      .extension()
      .and_then(|extension| extension.to_str()),
  };
  match (named, attachment.content_type.as_str()) {
    (Some(named), _) if named.chars().all(|c| c.is_ascii_alphanumeric()) => named,
    (_, "image/png") => "png",
    (_, "image/jpeg") => "jpg",
    (_, "image/svg+xml") => "svg",
    (_, "video/webm") => "webm",
    (_, "video/mp4") => "mp4",
    (_, "application/pdf") => "pdf",
    (_, "application/zip") => "zip",
    _ => "bin",
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn image() -> Attachment {
    Attachment {
      name: "screenshot".into(),
      content_type: "image/png".into(),
      body: AttachmentBody::Bytes(vec![0x89, 0x50]),
      step_id: None,
    }
  }

  #[test]
  fn skipping_is_of_all_or_of_some_types() {
    let skips = |option: Value| Skip::of(Some(&option)).skips(&image());
    assert!(skips(json!(true)));
    assert!(!skips(json!(false)));
    assert!(skips(json!(["video/webm", "image/png"])));
    assert!(!skips(json!(["video/webm"])));
  }

  #[test]
  fn external_attachments_are_files_beside_the_report() {
    let dir = tempfile::tempdir().expect("a directory");
    let mut options = BTreeMap::from([("externalAttachments".to_string(), json!(true))]);
    let report = dir.path().join("report.html");
    let of = |options: &BTreeMap<String, Value>| {
      let attachments = Attachments::configured("cucumber-html", options, &report);
      attachments.message(&image()).expect("a message")["url"]
        .as_str()
        .expect("where it is")
        .to_string()
    };
    let url = of(&options);
    let extension = Path::new(&url).extension().and_then(|extension| extension.to_str());
    assert!(url.starts_with("data/") && extension == Some("png"), "{url}");
    assert_eq!(std::fs::read(dir.path().join(&url)).expect("the file"), [0x89, 0x50]);
    options.insert("attachmentsBaseURL".into(), json!("https://example.com/kept"));
    assert_eq!(of(&options), url.replace("data/", "https://example.com/kept/"));
  }
}
