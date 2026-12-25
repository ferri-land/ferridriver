//! `commands`: programs the operator declared, for a script to run by name.

use std::collections::BTreeMap;
use std::sync::Arc;

use ferrijs::js::{Ctx, Object, Opt, Value};

use crate::bindings::convert::{json_to_js, serde_from_js, serde_to_js, throw_named};
use crate::command_spec::CommandSpec;
use crate::session_procs::SessionProcs;

/// The `commands` object of a script: the commands `[scripting.allow]` declares
/// (default-deny) plus the session's durable persistent-process registry.
///
/// - `run(name, vars?)` — one-shot: resolve `${vars}` strictly, execute
///   (argv or `sh -c` per the spec), bounded by timeout + output cap,
///   shaped per the declared output mode.
/// - `start(name, vars?)` / `status(name)` / `stop(name)` — persistent:
///   manage a long-running process whose lifetime is the session's.
#[ferrijs::class(rename = "Commands")]
pub struct CommandsJs {
  allowed: Arc<BTreeMap<String, CommandSpec>>,
  procs: Option<Arc<SessionProcs>>,
}

impl CommandsJs {
  pub(crate) fn new(allowed: Arc<BTreeMap<String, CommandSpec>>, procs: Option<Arc<SessionProcs>>) -> Self {
    Self { allowed, procs }
  }

  /// A real `Error`: the ctx-free conversion error is rendered through
  /// `QuickJS`'s 256-byte format buffer, which cut process diagnostics and
  /// output tails short.
  fn cmd_err(ctx: &Ctx<'_>, verb: &str, msg: impl std::fmt::Display) -> ferrijs::js::Error {
    throw_named(ctx, "Error", format!("{verb}: {msg}"))
  }

  fn spec(&self, ctx: &Ctx<'_>, verb: &str, name: &str) -> ferrijs::js::Result<CommandSpec> {
    self.allowed.get(name).cloned().ok_or_else(|| {
      Self::cmd_err(
        ctx,
        verb,
        format!("\"{name}\" is not in the commands allow-list for this tool"),
      )
    })
  }

  fn vars_of<'js>(ctx: &Ctx<'js>, vars: Opt<Value<'js>>) -> ferrijs::js::Result<BTreeMap<String, serde_json::Value>> {
    match vars.0 {
      Some(v) if !v.is_undefined() && !v.is_null() => serde_from_js(ctx, v),
      _ => Ok(BTreeMap::new()),
    }
  }

  fn registry(&self, ctx: &Ctx<'_>, verb: &str) -> ferrijs::js::Result<&Arc<SessionProcs>> {
    self
      .procs
      .as_ref()
      .ok_or_else(|| Self::cmd_err(ctx, verb, "persistent commands are unavailable in this context"))
  }
}

#[ferrijs::methods]
impl CommandsJs {
  /// One-shot: run to completion and return the full result (exit code,
  /// stdout, stderr).
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when `name` is not in the commands allow-list, a variable
  /// does not resolve, persistent commands are unavailable, or the process
  /// cannot run; with a `TypeError` for a malformed `vars`.
  #[js(rename = "exec")]
  pub async fn exec<'js>(&self, ctx: Ctx<'js>, name: String, vars: Opt<Value<'js>>) -> ferrijs::js::Result<Value<'js>> {
    let spec = self.spec(&ctx, "commands.exec", &name)?;
    let vars_map = Self::vars_of(&ctx, vars)?;
    let resolved = spec
      .resolve(&vars_map)
      .map_err(|m| Self::cmd_err(&ctx, "commands.exec", format!("{name}: {m}")))?;
    let registry = self.registry(&ctx, "commands.exec")?;
    let result = Box::pin(registry.exec_oneshot(&resolved))
      .await
      .map_err(|m| Self::cmd_err(&ctx, "commands.exec", format!("{name}: {m}")))?;
    serde_to_js(&ctx, &result)
  }

  /// One-shot: run to completion and return shaped stdout.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when `name` is not in the commands allow-list, a variable
  /// does not resolve, persistent commands are unavailable, or the run fails;
  /// with a `TypeError` for a malformed `vars`.
  #[js(rename = "run")]
  pub async fn run<'js>(&self, ctx: Ctx<'js>, name: String, vars: Opt<Value<'js>>) -> ferrijs::js::Result<Value<'js>> {
    let spec = self.spec(&ctx, "commands.run", &name)?;
    let vars_map = Self::vars_of(&ctx, vars)?;
    let resolved = spec
      .resolve(&vars_map)
      .map_err(|m| Self::cmd_err(&ctx, "commands.run", format!("{name}: {m}")))?;
    let registry = self.registry(&ctx, "commands.run")?;
    let value = Box::pin(registry.run_oneshot(&resolved))
      .await
      .map_err(|m| Self::cmd_err(&ctx, "commands.run", format!("{name}: {m}")))?;
    json_to_js(&ctx, &value)
  }

  /// Persistent: start (idempotent if already running). Returns
  /// `{ name, pid }`.
  ///
  /// # Errors
  ///
  /// Throws an `Error` when `name` is not in the commands allow-list, a variable does
  /// not resolve, persistent commands are unavailable, or the process cannot
  /// start; a `TypeError` for a malformed `vars`.
  #[js(rename = "start")]
  pub fn start<'js>(&self, ctx: Ctx<'js>, name: String, vars: Opt<Value<'js>>) -> ferrijs::js::Result<Value<'js>> {
    let spec = self.spec(&ctx, "commands.start", &name)?;
    let vars_map = Self::vars_of(&ctx, vars)?;
    let resolved = spec
      .resolve(&vars_map)
      .map_err(|m| Self::cmd_err(&ctx, "commands.start", format!("{name}: {m}")))?;
    let pid = self
      .registry(&ctx, "commands.start")?
      .start(&name, &resolved)
      .map_err(|m| Self::cmd_err(&ctx, "commands.start", format!("{name}: {m}")))?;
    let obj = Object::new(ctx)?;
    obj.set("name", name)?;
    obj.set("pid", pid)?;
    Ok(obj.into_value())
  }

  /// Persistent, interactive: start with piped stdin. Returns `{ name, pid }`.
  ///
  /// # Errors
  ///
  /// Throws an `Error` when `name` is not in the commands allow-list, a variable does
  /// not resolve, persistent commands are unavailable, or the process cannot
  /// start; a `TypeError` for a malformed `vars`.
  #[js(rename = "open")]
  pub fn open<'js>(&self, ctx: Ctx<'js>, name: String, vars: Opt<Value<'js>>) -> ferrijs::js::Result<Value<'js>> {
    let resolved = self
      .spec(&ctx, "commands.open", &name)?
      .resolve(&Self::vars_of(&ctx, vars)?)
      .map_err(|m| Self::cmd_err(&ctx, "commands.open", m))?;
    let pid = self
      .registry(&ctx, "commands.open")?
      .open(&name, &resolved)
      .map_err(|m| Self::cmd_err(&ctx, "commands.open", m))?;
    let obj = Object::new(ctx)?;
    obj.set("name", name)?;
    obj.set("pid", pid)?;
    Ok(obj.into_value())
  }

  /// Persistent: write `data` to the process's stdin (`undefined` closes it).
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when persistent commands are unavailable or
  /// the process cannot be written to.
  #[js(rename = "write")]
  pub async fn write(&self, ctx: Ctx<'_>, name: String, data: Option<String>) -> ferrijs::js::Result<()> {
    self
      .registry(&ctx, "commands.write")?
      .write(&name, data)
      .await
      .map_err(|m| Self::cmd_err(&ctx, "commands.write", m))
  }

  /// Persistent: the next stdout line.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when persistent commands are unavailable, the
  /// read fails, or no line arrives within `timeoutMs` (30s by default).
  #[js(rename = "read")]
  pub async fn read(
    &self,
    ctx: Ctx<'_>,
    name: String,
    timeout_ms: Opt<u64>,
  ) -> ferrijs::js::Result<crate::bindings::convert::Null<String>> {
    let ms = timeout_ms.0.unwrap_or(30_000);
    let line = tokio::time::timeout(
      std::time::Duration::from_millis(ms),
      self.registry(&ctx, "commands.read")?.read(&name),
    )
    .await
    .map_err(|_| Self::cmd_err(&ctx, "commands.read", format!("stdout timed out after {ms}ms")))?
    .map_err(|m| Self::cmd_err(&ctx, "commands.read", m))?;
    Ok(crate::bindings::convert::Null(line))
  }

  /// Persistent: wait until the process's output contains `text`.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when persistent commands are unavailable, the
  /// read fails, or `text` does not appear within `timeoutMs` (30s by
  /// default).
  #[js(rename = "waitForOutput")]
  pub async fn wait_for_output(
    &self,
    ctx: Ctx<'_>,
    name: String,
    text: String,
    timeout_ms: Opt<u64>,
  ) -> ferrijs::js::Result<String> {
    let ms = timeout_ms.0.unwrap_or(30_000);
    tokio::time::timeout(
      std::time::Duration::from_millis(ms),
      self
        .registry(&ctx, "commands.waitForOutput")?
        .wait_for_output(&name, &text),
    )
    .await
    .map_err(|_| {
      Self::cmd_err(
        &ctx,
        "commands.waitForOutput",
        format!("process `{name}` did not emit {text:?} within {ms}ms"),
      )
    })?
    .map_err(|m| Self::cmd_err(&ctx, "commands.waitForOutput", m))
  }

  /// Persistent: wait for the process to exit; its exit code.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when persistent commands are unavailable, the
  /// wait fails, or the process does not exit within `timeoutMs` (30s by
  /// default).
  #[js(rename = "wait")]
  pub async fn wait(&self, ctx: Ctx<'_>, name: String, timeout_ms: Opt<u64>) -> ferrijs::js::Result<i32> {
    let ms = timeout_ms.0.unwrap_or(30_000);
    tokio::time::timeout(
      std::time::Duration::from_millis(ms),
      self.registry(&ctx, "commands.wait")?.wait(&name),
    )
    .await
    .map_err(|_| {
      Self::cmd_err(
        &ctx,
        "commands.wait",
        format!("process `{name}` did not exit within {ms}ms"),
      )
    })?
    .map_err(|m| Self::cmd_err(&ctx, "commands.wait", m))
  }

  /// Persistent: running?/exit code + the buffered stdout/stderr tail.
  ///
  /// # Errors
  ///
  /// Throws an `Error` when persistent commands are unavailable or the
  /// process is unknown.
  #[js(rename = "status")]
  pub fn status<'js>(
    &self,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine hands a method its `Ctx` by value"
    )]
    ctx: Ctx<'js>,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine extracts JS arguments by value; a `&T` parameter would mean a borrowed class instance"
    )]
    name: String,
  ) -> ferrijs::js::Result<Value<'js>> {
    let value = self
      .registry(&ctx, "commands.status")?
      .status(&name)
      .map_err(|m| Self::cmd_err(&ctx, "commands.status", m))?;
    json_to_js(&ctx, &value)
  }

  /// Persistent: kill the process group.
  ///
  /// # Errors
  ///
  /// Rejects with an `Error` when persistent commands are unavailable or the
  /// process cannot be stopped.
  #[js(rename = "stop")]
  pub async fn stop(&self, ctx: Ctx<'_>, name: String) -> ferrijs::js::Result<()> {
    self
      .registry(&ctx, "commands.stop")?
      .stop(&name)
      .await
      .map_err(|m| Self::cmd_err(&ctx, "commands.stop", m))
  }
}
