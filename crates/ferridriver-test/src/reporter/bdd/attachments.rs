//! Which attachments a Cucumber report carries, and where it keeps them.

use std::collections::BTreeMap;
use std::path::Path;

use base64::Engine as _;
use serde_json::{Value, json};

use crate::model::{Attachment, AttachmentBody};
use crate::reporter::base::{bool_option, str_option};
use crate::reporter::store::Store;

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
    let store = bool_option(options, name, "externalAttachments")
      .then(|| Store::beside(report, str_option(options, "attachmentsBaseURL")));
    Self {
      skip: Skip::of(options.get("skipAttachments")),
      store,
    }
  }

  /// The `body` of the message of `attachment` and how it is written, `None`
  /// where the report leaves it out.
  #[must_use]
  pub fn message(&mut self, attachment: &Attachment) -> Option<Value> {
    if self.skip.skips(attachment) {
      return None;
    }
    let media_type = attachment.content_type.as_str();
    let textual = media_type.starts_with("text/") || media_type.contains("json") || media_type.contains("xml");
    let mut message = match &mut self.store {
      Some(store) if !textual => json!({
        "body": "",
        "contentEncoding": "IDENTITY",
        "url": store.keep(attachment)?,
      }),
      _ => embedded(attachment, textual)?,
    };
    message["mediaType"] = json!(media_type);
    // Any other name says what it is, not what to save it as.
    if attachment.name.contains('.') {
      message["fileName"] = json!(attachment.name);
    }
    Some(message)
  }

  /// Take out what the report of an earlier run left beside this one.
  pub fn sweep(&self) {
    if let Some(store) = &self.store {
      store.sweep();
    }
  }
}

/// The body of `attachment` as part of its message.
fn embedded(attachment: &Attachment, textual: bool) -> Option<Value> {
  let read;
  let bytes = match &attachment.body {
    AttachmentBody::Bytes(bytes) => bytes,
    AttachmentBody::Path(path) => {
      read = std::fs::read(path).ok()?;
      &read
    },
  };
  Some(match std::str::from_utf8(bytes) {
    Ok(text) if textual => json!({ "body": text, "contentEncoding": "IDENTITY" }),
    _ => json!({
      "body": base64::engine::general_purpose::STANDARD.encode(bytes),
      "contentEncoding": "BASE64",
    }),
  })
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
  fn external_attachments_are_files_and_text_stays() {
    let dir = tempfile::tempdir().expect("a directory");
    let options = BTreeMap::from([("externalAttachments".to_string(), json!(true))]);
    let mut attachments = Attachments::configured("cucumber-html", &options, &dir.path().join("report.html"));
    let picture = attachments.message(&image()).expect("a message");
    assert_eq!(picture["body"], "");
    assert!(
      picture["url"]
        .as_str()
        .is_some_and(|url| url.starts_with("report-data/")),
      "{picture}"
    );
    let text = attachments.message(&Attachment {
      content_type: "text/plain".into(),
      body: AttachmentBody::Bytes(b"hello".to_vec()),
      ..image()
    });
    assert_eq!(text.expect("a message")["body"], "hello");
  }
}
