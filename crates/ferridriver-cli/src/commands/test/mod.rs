//! `ferridriver test`: specs, feature files and tests in Rust, in one run.

mod plans;
mod rust;

use std::path::Path;
use std::sync::Arc;

use ferridriver_config::FerridriverConfig;
use ferridriver_script::{ReloadExtensions, ScriptCaps};
use ferridriver_test::config::{CliOverrides, RunOverrides, Shuffle, TestConfig, TestLocation};
use ferridriver_test::runner::TestRunner;
use ferridriver_test::tags::TagExpression;
use ferridriver_test::{ListFormat, exit, files};

use crate::commands::{bootstrap, extensions, script_setup};
use crate::error::usage;
use crate::{cli, ui};

pub(crate) async fn run(config: FerridriverConfig, args: cli::TestArgs) -> anyhow::Result<()> {
  let how = How {
    lists: args.list,
    has_ui: args.ui,
    watches: args.watch,
    ui_port: args.ui_port,
  };
  let Some((suite, mut runner)) = Box::pin(prepare(config, args)).await? else {
    return Ok(());
  };
  let pool = Arc::clone(&suite.pool);
  let code = if how.has_ui || how.watches {
    let cwd = suite.cwd.clone();
    let plans = suite.factory(runner.project_plans());
    if how.has_ui {
      Box::pin(runner.serve_ui(plans, cwd, how.ui_port)).await
    } else {
      Box::pin(runner.run_watch(plans, cwd)).await
    }
  } else {
    Box::pin(run_once(&mut runner, &suite, how.lists)).await
  };
  plans::tear_down(&pool).await;
  crate::error::reported_status(ferridriver_bdd::finish_sessions(code).await)
}

/// What the tests are found for.
struct How {
  lists: bool,
  has_ui: bool,
  watches: bool,
  ui_port: Option<u16>,
}

/// The tests that `args` name and what runs them, or nothing where only the steps were asked for.
async fn prepare(
  config: FerridriverConfig,
  args: cli::TestArgs,
) -> anyhow::Result<Option<(Box<plans::Suite>, Box<TestRunner>)>> {
  let caps = ScriptCaps::from_scripting(&config.scripting);
  let reload = Box::pin(equip(&config, &caps)).await?;
  let mut overrides = overrides_of(&args)?;
  let mut config = Box::pin(resolve(config, &caps, args.debug, &mut overrides)).await?;
  if overrides.run.shuffle.is_none() {
    overrides.run.shuffle = config.shuffle.as_ref().and_then(Shuffle::seed);
  }
  if args.list_steps {
    list_steps(&config).await?;
    return Ok(None);
  }

  let cwd = std::env::current_dir()?;
  files::set_default_match(&mut config);
  config.command_line.files = named_files(&overrides, &cwd);
  // Listing matches steps exactly as a dry run does.
  config.bdd.dry_run |= args.list;
  let tags = overrides.tags.as_deref().map(TagExpression::parse).transpose();
  let suite = Box::new(plans::Suite {
    rust: rust::Rust::of(&config, &cwd, args.cargo_args, args.debug),
    projects: args.project,
    tags: tags.map_err(|error| usage(format!("--tag: {error}")))?,
    only_features: args.dry_run,
    config,
    cwd,
    reload,
    pool: Arc::default(),
  });
  let hooks = ferridriver_script::test_files::global_hooks(&suite.config, &suite.cwd)
    .await
    .map_err(|error| anyhow::anyhow!(error.message))?;
  let runner = Box::new(TestRunner::with_hooks((*suite.config).clone(), hooks, overrides));
  Ok(Some((suite, runner)))
}

/// Give the realms of this process what the config has for them. Answers how to load the
/// extensions again.
async fn equip(config: &FerridriverConfig, caps: &ScriptCaps) -> anyhow::Result<ReloadExtensions> {
  let sidecars = script_setup::sidecar_specs(config);
  ferridriver_script::test_files::set_test_script_caps(caps.clone());
  ferridriver_script::test_files::set_test_sidecars(sidecars.clone());
  ferridriver_bdd::js::set_bdd_script_caps(caps.clone());
  ferridriver_bdd::js::set_bdd_sidecars(sidecars);
  let (loaded, reload) = Box::pin(extensions::for_suite(config)).await?;
  plans::set_extensions(&loaded);
  Ok(reload)
}

async fn run_once(runner: &mut TestRunner, suite: &plans::Suite, is_listing: bool) -> i32 {
  let plans = match Box::pin(suite.plans(None)).await {
    Ok(plans) => plans,
    Err(error) => {
      ui::stderrln!("{error}");
      return error.exit_code();
    },
  };
  let config = &suite.config;
  if plans.is_empty() && !is_listing {
    if config.run.pass_with_no_tests {
      return exit::PASSED;
    }
    let patterns: Vec<String> = config.run.test_match.iter().map(ToString::to_string).collect();
    ui::stderrln!("Error: No tests found (testMatch: {})", patterns.join(", "));
    return exit::FAILED;
  }
  runner.set_project_plans(plans.per_project);
  if is_listing {
    let format = if ui::json() {
      ListFormat::Json
    } else {
      ListFormat::Default
    };
    return ferridriver_bdd::list(runner, &plans.shared, &plans.issues, config.bdd.strict, format);
  }
  Box::pin(runner.run_with_signals(plans.shared)).await
}

/// What the flags say over the config.
fn overrides_of(args: &cli::TestArgs) -> anyhow::Result<CliOverrides> {
  let (test_files, locations) = split_locations(&args.files);
  let shard = args.shard()?;
  let browser = &args.browser;
  Ok(CliOverrides {
    quiet: ui::quiet(),
    tags: args.tag.clone(),
    steps: args.steps.clone(),
    dry_run: args.dry_run,
    only_changed: args.only_changed.clone(),
    profile: args.profile.clone(),
    module_aliases: args.module_alias.clone(),
    update_source_method: args.update_source_method,
    trace: args.trace,
    video: args.video,
    ui: args.ui,
    ui_port: args.ui_port,
    headless_override: browser.headless_override(),
    browser: browser.browser.map(|kind| kind.name().to_owned()),
    backend: browser.backend_name().map(str::to_string),
    transport: browser.transport_override(),
    channel: browser.channel.clone(),
    executable_path: browser.executable_path.clone(),
    // Unset, the config decides: launch, or the instance's own connection.
    connect: (browser.connect.is_some() || browser.auto_connect.is_some()).then(|| browser.connect_mode()),
    run: RunOverrides {
      test_files,
      locations,
      grep: args.grep.clone(),
      grep_invert: args.grep_invert.clone(),
      project_filter: args.project.clone(),
      last_failed: args.last_failed,
      test_ids: args.test_ids()?,
      shard_assignment: args.shard_assignment(shard.as_ref())?,
      shard,
      pass_with_no_tests: args.pass_with_no_tests,
      list_only: args.list,
      list_json: ui::json(),
      workers: args.workers,
      fully_parallel: args.fully_parallel.then_some(true),
      retries: args.retries.map(Into::into),
      timeout: args.timeout,
      max_failures: if args.stop { Some(1) } else { args.max_failures },
      repeat_each: args.repeat_each,
      // The run header reports the seed that a bare flag picks.
      shuffle: args.shuffle.clone().and_then(|seed| Shuffle::Named(seed).seed()),
      forbid_only: args.forbid_only,
      update_snapshots: args.update_snapshots,
      ignore_snapshots: args.ignore_snapshots,
      reporter: args.reporter.clone(),
      add_reporter: args.add_reporter.clone(),
      output_dir: args.output.as_ref().map(|dir| dir.display().to_string()),
      watch: args.watch,
      ..RunOverrides::default()
    },
    ..CliOverrides::default()
  })
}

/// Everything between "the overrides are filled in" and "the runner may
/// start": the debug session, the merged config, the module aliases and the
/// JavaScript reporters.
///
/// `--debug` is resolved here rather than by the caller because it has to see
/// `config.test` before [`ferridriver_test::config::resolve_config_from`]
/// consumes it.
async fn resolve(
  config: FerridriverConfig,
  caps: &ScriptCaps,
  debug: Option<ferridriver_test::debug::DebugMode>,
  overrides: &mut CliOverrides,
) -> anyhow::Result<Box<TestConfig>> {
  let extensions = extensions::configured(&config).await?;
  if let Some(mode) = debug {
    let setup = script_setup::resolve(&config, &std::env::current_dir()?, &[]).await?;
    ferridriver_script::debug_session::install(mode, setup.into_session_script(), overrides);
  }
  let secrets = config.secrets.resolve()?;
  let test_config = ferridriver_test::config::resolve_config_from(*config.test, overrides);
  let mut test_config = Box::new(test_config.map_err(|e| usage(format!("config error: {e}")))?);
  test_config.run.secrets = secrets;
  bootstrap::install_module_aliases(&test_config, &[])?;
  bootstrap::install_js_reporters(&test_config, caps).await?;
  extensions::install_reporters(extensions);
  Ok(test_config)
}

/// Split positional arguments into what discovery globs and what selects
/// tests by line: `tests/cart.spec.ts:12` discovers `tests/cart.spec.ts`
/// and runs the test on line 12. An argument whose path part is not a file
/// on disk stays a glob, so a pattern with a colon in it is left alone.
fn split_locations(args: &[String]) -> (Vec<String>, Vec<TestLocation>) {
  let mut files = Vec::with_capacity(args.len());
  let mut locations = Vec::new();
  for arg in args {
    match TestLocation::parse(arg) {
      Some(location) if Path::new(&location.file).is_file() => {
        if !files.contains(&location.file) {
          files.push(location.file.clone());
        }
        locations.push(location);
      },
      _ => files.push(arg.clone()),
    }
  }
  (files, locations)
}

/// The files among the arguments, which run also where no `testMatch` names them.
fn named_files(overrides: &CliOverrides, cwd: &Path) -> Vec<std::path::PathBuf> {
  let named = overrides.run.test_files.iter().map(std::path::PathBuf::from);
  named.filter(|file| cwd.join(file).is_file()).collect()
}

async fn list_steps(config: &TestConfig) -> anyhow::Result<()> {
  let steps = match ferridriver_bdd::collect_listed_steps(config).await {
    Ok(steps) => steps,
    Err(ferridriver_bdd::PlanError::Usage(message)) => return Err(usage(message)),
    Err(ferridriver_bdd::PlanError::Suite(message)) => anyhow::bail!("{message}"),
  };
  if ui::json() {
    return ui::print_json(&steps);
  }
  let mut table = ui::Table::new(&["KIND", "EXPRESSION", "SOURCE"]).flex(1);
  for step in &steps {
    let source = if step.line > 0 {
      format!("{}:{}", step.file, step.line)
    } else {
      step.file.clone()
    };
    table.row([step.kind.clone(), step.expression.clone(), ui::dim(&source)]);
  }
  table.print(ui::width());
  Ok(())
}
