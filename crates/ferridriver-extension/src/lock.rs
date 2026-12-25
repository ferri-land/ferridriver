//! `ferridriver.lock`: what an installed extension was when it was last looked at.
//!
//! A grant names a package and not what is in it, so an update could do with the
//! grant what nobody saw. Once there is a lock, an installed extension loads only as
//! it is written there. The project's own code changes as it is worked on and is not
//! in it.

use std::collections::BTreeMap;
use std::path::Path;

use ferridriver_script::CompiledBundleExt as _;
use serde::{Deserialize, Serialize};

use crate::host::Extension;
use crate::permissions::Permissions;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Lock {
  extensions: BTreeMap<String, Locked>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Locked {
  /// SHA-256 of every module it is made of.
  modules: String,
  permissions: Permissions,
}

impl Lock {
  /// None when there is no such file.
  pub(crate) fn read(path: &Path) -> Result<Option<Self>, String> {
    let text = match std::fs::read_to_string(path) {
      Ok(text) => text,
      Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
      Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let lock = serde_json::from_str(&text);
    lock.map(Some).map_err(|error| format!("{}: {error}", path.display()))
  }

  pub(crate) fn of(extensions: BTreeMap<String, Locked>) -> Self {
    Self { extensions }
  }

  pub(crate) fn write(&self, path: &Path) -> Result<(), String> {
    let text = serde_json::to_string_pretty(self).map_err(|error| error.to_string())?;
    std::fs::write(path, text + "\n").map_err(|error| format!("{}: {error}", path.display()))
  }

  /// What is different about an extension, if anything is.
  pub(crate) fn difference(&self, name: &str, now: &Locked) -> Option<String> {
    let review = "Look at it, then run `ferridriver ext lock`";
    let Some(locked) = self.extensions.get(name) else {
      return Some(format!("it is not in ferridriver.lock. {review}"));
    };
    let what = match (locked.permissions == now.permissions, locked.modules == now.modules) {
      (true, true) => return None,
      (true, false) => "its code",
      (false, _) => "what it asks for",
    };
    Some(format!("{what} is not what ferridriver.lock has. {review}"))
  }
}

/// `extension` as a lock has it.
pub(crate) async fn locked(extension: &Extension) -> Result<Locked, String> {
  let root = extension.path.parent().unwrap_or_else(|| Path::new("/"));
  let mut files = extension.program.shared.module.source_files(root);
  // Its own compile, for what it answers may not be served while this is asked.
  for module in extension
    .modules()
    .into_iter()
    .filter(|module| *module != extension.path)
  {
    let dir = module.parent().unwrap_or(root).to_path_buf();
    let bundle = ferridriver_script::bundle_and_compile_named(std::slice::from_ref(&module), &dir, "locked.js").await;
    files.extend(bundle.map_err(|error| error.message)?.source_files(&dir));
  }
  files.sort();
  files.dedup();
  let mut all = Vec::new();
  for file in files {
    let source = std::fs::read(&file).map_err(|error| format!("{}: {error}", file.display()))?;
    let name = file.strip_prefix(root).unwrap_or(&file);
    all.extend(name.to_string_lossy().replace('\\', "/").into_bytes());
    // So that no file can pass for the end of another.
    all.push(0);
    all.extend((source.len() as u64).to_le_bytes());
    all.extend(source);
  }
  Ok(Locked {
    modules: ferridriver::action_gate::sha256_hex(&all),
    permissions: extension.program.declaration().permissions.clone(),
  })
}
