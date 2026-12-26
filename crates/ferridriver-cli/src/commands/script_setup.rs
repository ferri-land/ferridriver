//! The scripting environment a `ferridriver` process hands to the engine.
//!
//! `ferridriver run` and a `ferridriver session host` resolve the same things
//! from the same config document — the script root and `artifacts`
//! directory, the capability grants, the loaded extensions, the engine limits and declared
//! sidecars — so they resolve them here, once. A script must not behave
//! differently depending on whether it runs locally or against a bound
//! session.

use std::path::Path;
use std::sync::Arc;

use ferridriver_config::FerridriverConfig;

/// The resolved scripting environment.
pub(crate) struct ScriptSetup {
  /// Directory a relative ES module import resolves against.
  pub script_root: std::path::PathBuf,
  /// Root for `artifacts.*`, or `None` when it could not be prepared.
  pub artifacts: Option<Arc<ferridriver_script::OutputDir>>,
  pub caps: ferridriver_script::ScriptCaps,
  pub extensions: ferridriver_script::Extensions,
  pub engine: ferridriver_script::ScriptEngineConfig,
  /// Values redacted from everything handed back. Also on `engine`, which
  /// covers the run itself; this copy is for what the host renders around it
  /// (the response sections and the echoed code).
  pub secrets: ferridriver::response::Secrets,
  /// Ceiling on the artifacts root, when the operator set one.
  pub artifacts_budget: Option<ferridriver::response::OutputBudget>,
}

impl ScriptSetup {
  /// The subset a session host needs. `secrets` and `artifacts_budget` stay
  /// behind: they describe what the CLI renders around a run, not how the
  /// host runs it (the engine already carries its own copy of `secrets`).
  #[must_use]
  pub(crate) fn into_session_script(self) -> ferridriver_script::SessionScriptConfig {
    ferridriver_script::SessionScriptConfig {
      script_root: self.script_root,
      artifacts: self.artifacts,
      caps: self.caps,
      extensions: self.extensions,
      engine: self.engine,
    }
  }
}

/// Resolve the scripting environment for `cwd` from `config`, adding any
/// `--extension` specs the caller typed (which resolve relative to `cwd`,
/// while config entries keep their declaring layer's directory).
///
/// # Errors
///
/// When the script root cannot be prepared, a secret cannot be had, or an extension
/// does not load. A missing artifacts root degrades to `None`: scripts can still
/// write through `fs`.
pub(crate) async fn resolve(
  config: &FerridriverConfig,
  cwd: &Path,
  extra_extensions: &[String],
) -> anyhow::Result<ScriptSetup> {
  let script_root = std::fs::canonicalize(cwd).map_err(|e| anyhow::anyhow!("script root ({}): {e}", cwd.display()))?;

  let artifacts_root = config.artifacts_root();
  let artifacts = match std::fs::create_dir_all(&artifacts_root)
    .map_err(|e| e.to_string())
    .and_then(|()| ferridriver_script::OutputDir::new(&artifacts_root).map_err(|e| e.message))
  {
    Ok(dir) => Some(Arc::new(dir)),
    Err(e) => {
      tracing::warn!(
        artifacts_root = %artifacts_root.display(),
        error = %e,
        "artifacts binding disabled: could not prepare artifacts_root; scripts can still write via fs"
      );
      None
    },
  };

  let caps = ferridriver_script::ScriptCaps::from_scripting(&config.scripting);
  let extensions = super::extensions::with_named(config, cwd, extra_extensions).await?;
  super::extensions::install_hooks(&extensions);

  // A misconfigured secrets source fails the run: silently continuing would
  // mean an operator who asked for redaction gets none and is not told.
  let secrets = ferridriver::response::Secrets::new(config.secrets.resolve()?);

  let artifacts_budget = config.artifacts.max_bytes.map(ferridriver::response::OutputBudget::new);

  let engine = ferridriver_script::ScriptEngineConfig {
    sidecars: sidecar_specs(config),
    secrets: secrets.clone(),
    artifacts_budget,
    ..Default::default()
  }
  .limited_by(&config.scripting.limits);

  Ok(ScriptSetup {
    script_root,
    artifacts,
    caps,
    extensions: extensions.for_scripts(),
    engine,
    secrets,
    artifacts_budget,
  })
}

/// Lower the declared `[[sidecars]]` config entries into the scripting
/// engine's `SidecarSpec`s. Shared by the `run`, `mcp`, `test` and session-host
/// paths so the same config table drives every host.
#[must_use]
pub(crate) fn sidecar_specs(config: &FerridriverConfig) -> Vec<ferridriver_script::sidecar::SidecarSpec> {
  config
    .sidecars
    .iter()
    .map(|s| ferridriver_script::sidecar::SidecarSpec {
      name: s.name.clone(),
      command: s.command.clone(),
      env: s
        .env
        .as_ref()
        .map_or_default(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()),
      cwd: s.cwd.clone(),
    })
    .collect()
}
