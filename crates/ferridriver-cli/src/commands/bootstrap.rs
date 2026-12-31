//! What every command needs before it can run.
//!
//! Resolving the config layer stack is not a command's job — it happens once,
//! the same way, whichever command was named. This module holds the parts of
//! that resolution too specific to belong in `ferridriver-config`: what a
//! subcommand counts as for extension purposes, which process-wide hooks a
//! `.ts` config layer needs installed before it can be evaluated, and how the
//! bundler and reporter registries get populated from the resolved document.

use std::path::Path;

use ferridriver_config::FerridriverConfig;

use crate::cli;

/// What the configured extensions give the config, each with its name.
pub(crate) type ContributedDefaults = Vec<(String, serde_json::Value)>;

/// Install how a `.ts` / `.js` layer becomes a document.
///
/// Only when the stack actually has one. A configuration written
/// entirely in `.toml` / `.yaml` / `.json` never reaches this — no
/// bundler, no JavaScript runtime, nothing to pay for a feature it does
/// not use. That is a property of where the loader is called from, not
/// a flag anyone has to remember to check.
pub(crate) fn install_module_loader(config: &FerridriverConfig, startup: &mut ferridriver_config::Startup) {
  if !startup.has_module_layer() {
    return;
  }
  let caps = ferridriver_script::ScriptCaps::from_scripting(&config.scripting);
  startup.set_module_loader(std::sync::Arc::new(move |path: &Path| {
    let path = path.to_path_buf();
    let caps = caps.clone();
    let cwd = std::env::current_dir()?;
    // The loader is called from a synchronous fold, and evaluating a
    // module is async — so it runs on its own runtime rather than
    // blocking the one the command is already on.
    std::thread::scope(|scope| {
      scope
        .spawn(move || {
          let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
          runtime
            .block_on(ferridriver_script::config_module::evaluate(&path, &cwd, caps))
            .map_err(|e| anyhow::anyhow!("{}", e.message))
        })
        .join()
        .map_err(|_| anyhow::anyhow!("config module evaluation panicked"))?
    })
  }));
}

/// Compile every JS reporter the config names and install the factory
/// `create_reporters` consults for a name outside its built-in table.
/// Runs before the runner is built, because a reporter that cannot load
/// has to fail the command rather than the run.
pub(crate) async fn install_js_reporters(
  test: &ferridriver_test::config::TestConfig,
  caps: &ferridriver_script::ScriptCaps,
) -> anyhow::Result<()> {
  let cwd = std::env::current_dir()?;
  // A reporter prints to the terminal, as it does under Playwright.
  let console: std::sync::Arc<dyn ferridriver_script::ConsoleSink> =
    std::sync::Arc::new(super::run::console::StreamingConsole);
  ferridriver_script::reporter::install(test, &cwd, caps, Some(console))
    .await
    .map_err(|e| anyhow::anyhow!("{}", e.message))
}

/// Install the config's `[bundler]` section (import aliases, virtual
/// modules, resolution controls) plus `[test].tsconfig` into the
/// process-global slot every bundle path reads. Relative paths resolve
/// against the config file's directory, falling back to the cwd for a
/// default/in-memory config.
///
/// Runs before the subcommand dispatch because a session or compile
/// runtime built before the install would bundle against an empty
/// environment for its whole life.
pub(crate) fn install_bundler_env(config: &FerridriverConfig) {
  let base = config
    .source_dir
    .clone()
    .or_else(|| std::env::current_dir().ok())
    .unwrap_or_else(|| std::path::PathBuf::from("."));
  let env = ferridriver_script::bundle::BundlerEnv::from_config(&config.bundler, &base)
    .with_tsconfig(config.test.run.tsconfig.as_deref(), &base);
  ferridriver_script::bundle::set_bundler_env(env);
}

/// Install `[test].moduleAliases`, what `[test].nativeMsw` stands for and any `--module-alias` flags into
/// the process-global slot the native module resolver, the throwaway
/// compile runtimes and the rolldown externals all read.
///
/// Runs at startup for EVERY subcommand, before anything bundles: the
/// table is read by the first resolver built, and a session created
/// before an alias arrives would keep resolving without it. The
/// resolved-config path re-states the same table later, which the
/// merge treats as the no-op it is.
pub(crate) fn install_module_aliases(
  test: &ferridriver_test::config::TestConfig,
  flags: &[String],
) -> anyhow::Result<()> {
  let mut table: Vec<(String, String)> = test
    .run
    .module_aliases
    .iter()
    .map(|(k, v)| (k.clone(), v.clone()))
    .collect();
  if test.native_msw {
    for (from, to) in ferridriver_script::MSW_ALIASES {
      if !test.run.module_aliases.contains_key(*from) {
        table.push(((*from).to_owned(), (*to).to_owned()));
      }
    }
  }
  for spec in flags {
    let (from, to) = spec
      .split_once('=')
      .ok_or_else(|| anyhow::anyhow!("invalid --module-alias {spec:?} (expected <specifier>=<native module>)"))?;
    table.push((from.trim().to_string(), to.trim().to_string()));
  }
  ferridriver_script::set_module_aliases(table).map_err(|e| anyhow::anyhow!("{e}"))
}

/// `--module-alias` flags of whichever subcommand carries them, so the
/// merge can happen at startup rather than inside one subcommand's
/// config resolution.
pub(crate) fn module_alias_flags(command: &cli::Command) -> &[String] {
  match command {
    cli::Command::Test(args) => &args.module_alias,
    _ => &[],
  }
}
