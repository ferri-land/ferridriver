//! `[extensions]`: each extension by name, what it may have and its settings.

use std::fmt;

use serde::de::value::MapAccessDeserializer;
use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::ExtensionSpec;

/// One extension: a path, or a table when there is more to say.
///
/// ```toml
/// [extensions]
/// wdio = "ferridriver-wdio"
///
/// [extensions.acme]
/// path = "./extensions/acme.ts"
/// allow = { net = ["api.example.com"], page = "control" }
/// settings = { region = "eu" }
/// ```
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionConfig {
  /// Its module, or the package it is in.
  pub path: String,
  /// What it is granted. Without this, one that lies beside the config that names
  /// it gets what it asks for and any other gets nothing.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub allow: Option<ExtensionPermissions>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub settings: Option<serde_json::Value>,
}

impl<'de> Deserialize<'de> for ExtensionConfig {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Table {
      path: String,
      #[serde(default)]
      allow: Option<ExtensionPermissions>,
      #[serde(default)]
      settings: Option<serde_json::Value>,
    }

    struct PathOrTable;

    impl<'de> Visitor<'de> for PathOrTable {
      type Value = ExtensionConfig;

      fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the path of an extension, or a table with its `path`")
      }

      fn visit_str<E: de::Error>(self, path: &str) -> Result<ExtensionConfig, E> {
        Ok(ExtensionConfig {
          path: path.to_owned(),
          allow: None,
          settings: None,
        })
      }

      fn visit_map<A: MapAccess<'de>>(self, table: A) -> Result<ExtensionConfig, A::Error> {
        let Table { path, allow, settings } = Table::deserialize(MapAccessDeserializer::new(table))?;
        Ok(ExtensionConfig { path, allow, settings })
      }
    }

    deserializer.deserialize_any(PathOrTable)
  }
}

/// Everything an extension can hold. Empty is nothing at all.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPermissions {
  /// Hosts `fetch` may reach: `api.example.com`, `*.example.com`, `localhost:3000`.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub net: Vec<String>,
  /// Programs it may run, each with the arguments they must start with: `git`,
  /// or `git status`. One of these runs with all the rights of the user.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub run: Vec<String>,
  /// Files and directories it may read.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub read: Vec<String>,
  /// Files and directories it may write.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub write: Vec<String>,
  /// The page a tool was called on.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub page: Option<PageAccess>,
  /// Code of it that runs beside the tests, with all their rights: fixtures, steps,
  /// matchers and the modules it replaces. Asked for by having any.
  #[serde(skip_serializing_if = "std::ops::Not::not")]
  pub test: bool,
  /// Secrets of `[secrets.scoped]` it may send, each to the origins that one names.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub secrets: Vec<String>,
  /// Processes of `[[sidecars]]` it may talk to.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub sidecars: Vec<String>,
  /// What it is told of and may refuse or change. An extension asks for these by
  /// having them.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub hooks: Vec<ExtensionHook>,
}

/// A place where ferridriver asks its extensions, or tells them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExtensionHook {
  /// A form submission, a request that changes something, or a call of a page's own
  /// tool, before it happens. It may refuse.
  #[serde(rename = "approval")]
  Approval,
  /// An action that found no element. It may name another selector.
  #[serde(rename = "locator:failed")]
  LocatorFailed,
  /// A tool of the MCP server, before it is called. It may refuse.
  #[serde(rename = "tool:before")]
  ToolBefore,
  /// The same tool once it has ended.
  #[serde(rename = "tool:after")]
  ToolAfter,
}

impl ExtensionHook {
  pub const ALL: [Self; 4] = [Self::Approval, Self::LocatorFailed, Self::ToolBefore, Self::ToolAfter];

  #[must_use]
  pub const fn name(self) -> &'static str {
    match self {
      Self::Approval => "approval",
      Self::LocatorFailed => "locator:failed",
      Self::ToolBefore => "tool:before",
      Self::ToolAfter => "tool:after",
    }
  }
}

impl ExtensionPermissions {
  /// Whether it has files of any kind.
  #[must_use]
  pub fn files(&self) -> bool {
    !(self.read.is_empty() && self.write.is_empty())
  }
}

/// How much of a page an extension gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PageAccess {
  /// All of it, and with it whatever the browser can reach.
  Control,
}

/// An [`ExtensionConfig`] with its name and the directory of the file it is from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NamedExtension {
  /// None for one named on the command line, which goes by its own name.
  pub name: Option<String>,
  pub spec: ExtensionSpec,
  pub allow: Option<ExtensionPermissions>,
  pub settings: serde_json::Value,
}

impl NamedExtension {
  /// One given by its path alone, as `--extension` takes it.
  #[must_use]
  pub fn at(spec: impl Into<String>, base_dir: impl Into<std::path::PathBuf>) -> Self {
    Self {
      name: None,
      spec: ExtensionSpec {
        spec: spec.into(),
        base_dir: base_dir.into(),
      },
      allow: None,
      settings: serde_json::json!({}),
    }
  }
}

/// Whether an extension or one of its tools can be called this: lower-case
/// letters, digits and dashes.
#[must_use]
pub fn is_extension_name(name: &str) -> bool {
  name.starts_with(|first: char| first.is_ascii_lowercase())
    && name
      .chars()
      .all(|letter| letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == '-')
}
