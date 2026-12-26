//! The configured extensions, loaded once for whichever command runs.

use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock};

use ferridriver::action_gate::ActionGate;
use ferridriver::heal::HealHook;
use ferridriver_config::{ExtensionHook, FerridriverConfig, NamedExtension};
use ferridriver_extension::{Extension, ExtensionReporters, Hooks, Host, Resources, Setup};
use futures::future::BoxFuture;
use tokio::sync::OnceCell;

use crate::cli;
use crate::commands::script_setup;

/// What the user's config has that an extension can be granted by name.
///
/// # Errors
///
/// When a secret of the config cannot be had.
pub(crate) fn setup(config: &FerridriverConfig) -> anyhow::Result<Setup> {
  Ok(Setup {
    strict: false,
    resources: Resources {
      secrets: Arc::new(config.secrets.resolve_scoped()?),
      sidecars: script_setup::sidecar_specs(config),
    },
    lock: lock_file(config),
  })
}

/// `ferridriver.lock`, beside the config.
pub(crate) fn lock_file(config: &FerridriverConfig) -> Option<std::path::PathBuf> {
  Some(config.source_dir.as_ref()?.join("ferridriver.lock"))
}

/// The extensions of `config`. It is one for the whole process: what they give the
/// config is read before the command has its own.
///
/// # Errors
///
/// When one of them does not load.
pub(crate) async fn configured(config: &FerridriverConfig) -> anyhow::Result<Arc<Host>> {
  static LOADED: OnceCell<Arc<Host>> = OnceCell::const_new();
  let loaded = LOADED.get_or_try_init(|| async { load(config.named_extensions(), setup(config)?).await });
  loaded.await.cloned()
}

async fn load(named: Vec<NamedExtension>, setup: Setup) -> anyhow::Result<Arc<Host>> {
  let host = Box::pin(Host::load(&named, setup)).await;
  host.complete().map(Arc::new).map_err(anyhow::Error::msg)
}

/// The host whose hooks and reporters answer now, which a reload replaces.
static CURRENT: RwLock<Option<Arc<Host>>> = RwLock::new(None);

fn current() -> Arc<Host> {
  let current = CURRENT.read().unwrap_or_else(PoisonError::into_inner);
  current.clone().unwrap_or_default()
}

/// Have every browser context of this process ask the hooks of `host`.
pub(crate) fn install_hooks(host: &Arc<Host>) {
  *CURRENT.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(host));
  let hooks = Arc::new(Hooks::new(current).of_a_run());
  let gate: Arc<dyn ActionGate> = Arc::<Hooks>::clone(&hooks);
  let gate = host.has_hook(ExtensionHook::Approval).then_some(gate);
  ferridriver::everywhere::set_action_gate(gate);
  let healer: Arc<dyn HealHook> = hooks;
  let healer = host.has_hook(ExtensionHook::LocatorFailed).then_some(healer);
  ferridriver::everywhere::set_heal_hook(healer);
}

/// What a suite has of the extensions of `config`, with their hooks installed, and
/// how it loads them again when a file changes.
///
/// # Errors
///
/// When one of them does not load, or does not compile beside the tests.
pub(crate) async fn for_suite(
  config: &FerridriverConfig,
) -> anyhow::Result<(ferridriver_script::Extensions, ferridriver_script::ReloadExtensions)> {
  let host = configured(config).await?;
  install_hooks(&host);
  let mut watched: Vec<_> = host.extensions().iter().flat_map(Extension::modules).collect();
  watched.retain_mut(std::path::PathBuf::pop);
  watched.sort();
  watched.dedup();
  ferridriver_test::watch::watch_also(watched);
  let extensions = host.for_tests().await.map_err(anyhow::Error::msg)?;
  let (named, setup) = (config.named_extensions(), setup(config)?);
  let reload = move || -> BoxFuture<'static, Result<ferridriver_script::Extensions, String>> {
    let (named, setup) = (named.clone(), setup.clone());
    Box::pin(async move {
      let host = load(named, setup).await.map_err(|error| error.to_string())?;
      let extensions = host.for_tests().await?;
      install_hooks(&host);
      Ok(extensions)
    })
  };
  Ok((extensions, Arc::new(reload)))
}

/// Those of `config` and those that `--extension` names.
///
/// # Errors
///
/// When one of them does not load.
pub(crate) async fn with_named(config: &FerridriverConfig, cwd: &Path, named: &[String]) -> anyhow::Result<Arc<Host>> {
  if named.is_empty() {
    return configured(config).await;
  }
  let mut all = config.named_extensions();
  all.extend(named.iter().map(|spec| NamedExtension::at(spec, cwd)));
  load(all, setup(config)?).await
}

/// What the extensions give the config, for a command that has any use for them.
///
/// The MCP server serves without an extension that is broken, so its command takes
/// what the others give; the server says which failed.
///
/// # Errors
///
/// When one does not load and the command is not the MCP server.
pub(crate) async fn config_defaults(
  config: &FerridriverConfig,
  command: &cli::Command,
) -> anyhow::Result<Vec<(String, serde_json::Value)>> {
  if config.extensions.is_empty() || !uses_extensions(command) {
    return Ok(Vec::new());
  }
  if matches!(
    command,
    cli::Command::Mcp(_) | cli::Command::Config(_) | cli::Command::Doctor(_)
  ) {
    let host = Box::pin(Host::load(&config.named_extensions(), setup(config)?)).await;
    return Ok(host.config_defaults());
  }
  Ok(configured(config).await?.config_defaults())
}

fn uses_extensions(command: &cli::Command) -> bool {
  match command {
    cli::Command::Annotate(annotate) => annotate.mcp_port.is_some(),
    cli::Command::Mcp(_)
    | cli::Command::Bdd(_)
    | cli::Command::Test(_)
    | cli::Command::RustTest(_)
    | cli::Command::Run(_)
    | cli::Command::Session(_)
    | cli::Command::Config(_)
    | cli::Command::Doctor(_) => true,
    _ => false,
  }
}

/// Let a run name the reporters of the extensions. Whoever makes the others has to
/// have been installed.
pub(crate) fn install_reporters(host: Arc<Host>) {
  let others = ferridriver_test::reporter::reporter_factory();
  ferridriver_test::reporter::install_reporters(Some(Arc::new(ExtensionReporters::new(host, others))));
}
