//! `run(program, args)`: the programs an extension was granted.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use ferrijs::js::{Ctx, OrThrow as _, Result, Value};
use ferrijs::value;

use crate::permissions::{Permissions, may_run};

/// What of the environment a program gets: enough to find others and its own
/// settings, and none of the secrets a shell collects.
const ENVIRONMENT: &[&str] = &[
  "PATH",
  "HOME",
  "USER",
  "LANG",
  "TMPDIR",
  "SystemRoot",
  "PATHEXT",
  "TEMP",
  "TMP",
  "USERPROFILE",
  "APPDATA",
  "LOCALAPPDATA",
];

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) struct Commands {
  pub(crate) permissions: Arc<Permissions>,
  pub(crate) root: PathBuf,
}

#[derive(Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct RunOptions {
  timeout_ms: Option<u64>,
}

#[derive(serde::Serialize)]
struct Ran {
  /// Absent when a signal ended it.
  code: Option<i32>,
  stdout: String,
  stderr: String,
}

pub(crate) async fn run<'js>(
  ctx: Ctx<'js>,
  program: String,
  args: ferrijs::js::Opt<Vec<String>>,
  options: ferrijs::js::Opt<Value<'js>>,
) -> Result<Value<'js>> {
  let args = args.0.unwrap_or_default();
  let options: RunOptions = value::parse_opt_bag(&ctx, options)?.unwrap_or_default();
  let held = ferrijs::host::with(&ctx, |held: &mut Commands| {
    (Arc::clone(&held.permissions), held.root.clone())
  });
  let (permissions, root) = held.ok_or_else(|| value::error(&ctx, "this extension may not run programs"))?;
  if !may_run(&permissions, &program, &args) {
    let command = std::iter::once(program.as_str()).chain(args.iter().map(String::as_str));
    let command = command.collect::<Vec<_>>().join(" ");
    return Err(value::throw_named(
      &ctx,
      "PermissionDeniedError",
      format!("`{command}` is not among the commands this extension was granted"),
    ));
  }
  let limit = options.timeout_ms.map_or(DEFAULT_TIMEOUT, Duration::from_millis);
  let found = ferrijs::permissions::locate_program(&program)
    .ok_or_else(|| value::error(&ctx, format!("`{program}` is not installed")))?;
  let child = tokio::process::Command::new(found)
    .args(&args)
    .current_dir(root)
    .env_clear()
    .envs(
      ENVIRONMENT
        .iter()
        .filter_map(|name| Some((*name, std::env::var_os(name)?))),
    )
    .stdin(Stdio::null())
    .kill_on_drop(true)
    .output();
  let output = tokio::time::timeout(limit, child)
    .await
    .map_err(|_| value::error(&ctx, format!("`{program}` did not end within {} ms", limit.as_millis())))?
    .or_throw(&ctx)?;
  let ran = Ran {
    code: output.status.code(),
    stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
    stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
  };
  value::serde_to_js(&ctx, &ran)
}
