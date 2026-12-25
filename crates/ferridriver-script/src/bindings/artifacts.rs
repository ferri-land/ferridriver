//! `ArtifactsJs`: wrapper that gives scripts a dedicated write-scoped
//! directory for outputs like screenshots, PDFs, traces, downloaded bodies.
//!
//! Separate from `fs` (which is rooted at `script_root` and is primarily
//! for reading fixtures + importing modules). `artifacts` is rooted at
//! `artifacts_root` and is primarily for writing — keeps outputs out of
//! your source tree.
//!
//! Same sandbox rules as `fs`: absolute paths, `..`, and symlink escapes
//! are rejected. Names are resolved relative to the artifacts root.

use std::sync::Arc;

use ferrijs::js::Ctx;

use crate::bindings::convert::throw_named;
use crate::error::ScriptError;
use crate::output_dir::OutputDir;

#[ferrijs::class(rename = "Artifacts")]
pub struct ArtifactsJs {
  sandbox: Arc<OutputDir>,
}

impl ArtifactsJs {
  #[must_use]
  pub fn new(sandbox: Arc<OutputDir>) -> Self {
    Self { sandbox }
  }

  fn io_err(ctx: &Ctx<'_>, op: &'static str, err: &std::io::Error) -> ferrijs::js::Error {
    throw_named(ctx, "Error", format!("artifacts.{op}: {err}"))
  }

  fn path_err(ctx: &Ctx<'_>, err: &ScriptError) -> ferrijs::js::Error {
    throw_named(ctx, "Error", err.message.clone())
  }
}

#[ferrijs::methods]
impl ArtifactsJs {
  /// Absolute path to the artifacts root (read-only).
  #[js(get, rename = "root")]
  #[must_use]
  pub fn root(&self) -> String {
    self.sandbox.root().to_string_lossy().into_owned()
  }

  /// Write UTF-8 text to `name`. Creates parent directories as needed.
  ///
  /// Returns the absolute path written. The artifacts root defaults to a
  /// *relative* `.ferridriver/artifacts`, resolved against the server
  /// process's working directory rather than the caller's, so a bare "ok" left
  /// no way to find the file from a shell.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when `name` escapes the artifacts root or the write fails.
  #[js(rename = "write")]
  pub async fn write(&self, ctx: Ctx<'_>, name: String, contents: String) -> ferrijs::js::Result<String> {
    let resolved = self
      .sandbox
      .resolve_write(&name)
      .map_err(|e| Self::path_err(&ctx, &e))?;
    tokio::fs::write(&resolved, contents)
      .await
      .map_err(|e| Self::io_err(&ctx, "write", &e))?;
    Ok(resolved.to_string_lossy().into_owned())
  }

  /// Write raw bytes to `name`. Creates parent directories as needed.
  /// Use this for screenshots, PDFs, downloads, or any binary payload.
  ///
  /// Returns the absolute path written, for the same reason [`Self::write`]
  /// does.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when `name` escapes the artifacts root or the write fails.
  #[js(rename = "writeBytes")]
  pub async fn write_bytes<'js>(
    &self,
    ctx: Ctx<'js>,
    name: String,
    bytes: ferrijs::js::Value<'js>,
  ) -> ferrijs::js::Result<String> {
    let bytes = ferrijs::value::bytes_of(&ctx, &bytes, None)?;
    let resolved = self
      .sandbox
      .resolve_write(&name)
      .map_err(|e| Self::path_err(&ctx, &e))?;
    tokio::fs::write(&resolved, bytes)
      .await
      .map_err(|e| Self::io_err(&ctx, "writeBytes", &e))?;
    Ok(resolved.to_string_lossy().into_owned())
  }

  /// Read `name` as UTF-8 text.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when `name` escapes the artifacts root or the file cannot be read as
  /// UTF-8 text.
  #[js(rename = "read")]
  pub async fn read(&self, ctx: Ctx<'_>, name: String) -> ferrijs::js::Result<String> {
    let resolved = self.sandbox.resolve_read(&name).map_err(|e| Self::path_err(&ctx, &e))?;
    tokio::fs::read_to_string(&resolved)
      .await
      .map_err(|e| Self::io_err(&ctx, "read", &e))
  }

  /// Read `name` as raw bytes (a `Buffer` in JS).
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when `name` escapes the artifacts root or the file cannot be read.
  #[js(rename = "readBytes")]
  pub async fn read_bytes(&self, ctx: Ctx<'_>, name: String) -> ferrijs::js::Result<ferrijs::js::Buffer> {
    let resolved = self.sandbox.resolve_read(&name).map_err(|e| Self::path_err(&ctx, &e))?;
    tokio::fs::read(&resolved)
      .await
      .map(ferrijs::js::Buffer)
      .map_err(|e| Self::io_err(&ctx, "readBytes", &e))
  }

  /// List entries at the artifacts root (or a subdirectory).
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when the root cannot be listed.
  #[js(rename = "list")]
  pub async fn list(&self, ctx: Ctx<'_>) -> ferrijs::js::Result<Vec<String>> {
    let root = self.sandbox.root().to_path_buf();
    let mut entries = tokio::fs::read_dir(&root)
      .await
      .map_err(|e| Self::io_err(&ctx, "list", &e))?;
    let mut names = Vec::new();
    while let Some(entry) = entries.next_entry().await.map_err(|e| Self::io_err(&ctx, "list", &e))? {
      names.push(entry.file_name().to_string_lossy().into_owned());
    }
    Ok(names)
  }

  /// List entries in a subdirectory of the artifacts root.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when `subpath` escapes the artifacts root or cannot be listed.
  #[js(rename = "readdir")]
  pub async fn readdir(&self, ctx: Ctx<'_>, subpath: String) -> ferrijs::js::Result<Vec<String>> {
    let resolved = self
      .sandbox
      .resolve_read(&subpath)
      .map_err(|e| Self::path_err(&ctx, &e))?;
    let mut entries = tokio::fs::read_dir(&resolved)
      .await
      .map_err(|e| Self::io_err(&ctx, "readdir", &e))?;
    let mut names = Vec::new();
    while let Some(entry) = entries
      .next_entry()
      .await
      .map_err(|e| Self::io_err(&ctx, "readdir", &e))?
    {
      names.push(entry.file_name().to_string_lossy().into_owned());
    }
    Ok(names)
  }

  /// True if `name` exists inside the artifacts root.
  ///
  /// Paths that would escape the root are treated as non-existent (no
  /// exception thrown) so probing code can discover presence without having
  /// to try/catch sandbox errors.
  #[js(rename = "exists")]
  pub async fn exists(&self, name: String) -> bool {
    match self.sandbox.resolve_read(&name) {
      Ok(resolved) => tokio::fs::try_exists(&resolved).await.unwrap_or(false),
      Err(_) => false,
    }
  }

  /// Remove a file at `name`. Returns `false` if the file did not exist.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when an existing file cannot be removed.
  #[js(rename = "remove")]
  pub async fn remove(&self, ctx: Ctx<'_>, name: String) -> ferrijs::js::Result<bool> {
    let Ok(resolved) = self.sandbox.resolve_read(&name) else {
      return Ok(false);
    };
    match tokio::fs::remove_file(&resolved).await {
      Ok(()) => Ok(true),
      Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
      Err(e) => Err(Self::io_err(&ctx, "remove", &e)),
    }
  }
}
