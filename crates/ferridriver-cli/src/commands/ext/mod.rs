//! `ferridriver ext`: checking extensions while they are written, running their
//! commands, and holding installed ones to what was looked at.

mod typecheck;
pub(crate) mod types;

use std::io::Write as _;
use std::path::{Path, PathBuf};

use ferridriver_config::{FerridriverConfig, NamedExtension};
use ferridriver_extension::{Extension, Host};

use crate::cli;
use crate::commands::extensions;
use crate::ui;

pub(crate) async fn run(config: FerridriverConfig, args: cli::ExtArgs) -> anyhow::Result<()> {
  match args.command {
    cli::ExtCommand::Check(check) => {
      if check.watch {
        return Box::pin(check_loop(&config, &check)).await;
      }
      if Box::pin(check_once(&config, &check)).await?.ok {
        return Ok(());
      }
      Err(crate::error::AlreadyReported(ferridriver_test::exit::FAILED).into())
    },
    cli::ExtCommand::Dev(check) => Box::pin(check_loop(&config, &check)).await,
    cli::ExtCommand::Types(types) => write_types(types),
    cli::ExtCommand::Run(command) => run_command(&config, command).await,
    cli::ExtCommand::Lock => lock(&config).await,
  }
}

/// Put the declarations where an editor's TypeScript finds them without an install.
fn write_types(args: cli::ExtTypesArgs) -> anyhow::Result<()> {
  let root = match args.out {
    Some(dir) => dir,
    None => std::env::current_dir()?.join("node_modules"),
  };
  let mut out = std::io::stdout().lock();
  for (name, path) in types::materialize(&root)? {
    writeln!(out, "{name} -> {}", path.display())?;
  }
  writeln!(
    out,
    "\nBegin with `import {{ defineExtension }} from '@ferridriver/extension'`."
  )?;
  Ok(())
}

async fn run_command(config: &FerridriverConfig, args: cli::ExtRunArgs) -> anyhow::Result<()> {
  let host = extensions::configured(config).await?;
  let known = host.extensions().iter().find(|known| known.name == args.extension);
  let mut commands = known
    .into_iter()
    .flat_map(|known| &known.program.declaration().commands);
  let mut words = args.words.into_iter();
  let Some(name) = words.next() else {
    for command in commands {
      ui::stdoutln!("{}  {}", command.name, command.description);
    }
    return Ok(());
  };
  let words: Vec<String> = words.collect();
  if words.iter().any(|word| word == "--help" || word == "-h")
    && let Some(command) = commands.find(|command| command.name == name)
  {
    ui::stdoutln!("{}", ferridriver_extension::usage(&args.extension, command));
    return Ok(());
  }
  let answer = Box::pin(host.command(&args.extension, &name, words)).await;
  match answer.map_err(anyhow::Error::msg)? {
    serde_json::Value::Null => {},
    serde_json::Value::String(text) => ui::stdoutln!("{text}"),
    answer => ui::stdoutln!("{}", serde_json::to_string_pretty(&answer)?),
  }
  Ok(())
}

async fn lock(config: &FerridriverConfig) -> anyhow::Result<()> {
  let Some(path) = extensions::lock_file(config) else {
    anyhow::bail!("there is no config here to put a lock beside");
  };
  let setup = ferridriver_extension::Setup {
    lock: None,
    ..extensions::setup(config)?
  };
  let host = Box::pin(Host::load(&config.named_extensions(), setup)).await;
  let host = host.complete().map_err(anyhow::Error::msg)?;
  let locked = host.write_lock(&path).await.map_err(anyhow::Error::msg)?;
  ui::say(&format!("{locked} installed extension(s) in {}", ui::rel_path(&path)));
  Ok(())
}

struct Checked {
  ok: bool,
  /// Where an edit can change the answer.
  roots: Vec<PathBuf>,
}

/// What to check: the paths on the command line, else what the config names.
fn asked(config: &FerridriverConfig, paths: &[String]) -> anyhow::Result<Vec<NamedExtension>> {
  if !paths.is_empty() {
    let cwd = std::env::current_dir()?;
    return Ok(
      paths
        .iter()
        .map(|path| NamedExtension::at(path_or_package(path, &cwd), &cwd))
        .collect(),
    );
  }
  let configured = config.named_extensions();
  anyhow::ensure!(
    !configured.is_empty(),
    "no extensions: name one, or configure it under [extensions]"
  );
  Ok(configured)
}

/// A file typed on the command line needs no `./` before it.
fn path_or_package(typed: &str, cwd: &Path) -> String {
  if cwd.join(typed).exists() && !typed.starts_with(['.', '/']) {
    return format!("./{typed}");
  }
  typed.to_owned()
}

async fn check_once(config: &FerridriverConfig, args: &cli::ExtCheckArgs) -> anyhow::Result<Checked> {
  let asked = asked(config, &args.paths)?;
  let host = Box::pin(Host::load(&asked, extensions::setup(config)?)).await;
  let host = std::sync::Arc::new(host);
  let mut errors: Vec<(String, String)> = host.failures().to_vec();
  if let Err(problem) = host.for_tests().await {
    errors.push(("beside the tests".to_owned(), problem));
  }

  let mut modules: Vec<PathBuf> = host.extensions().iter().flat_map(Extension::modules).collect();
  // One that did not load is still worth the compiler's opinion.
  let unloaded = asked
    .iter()
    .filter_map(|asked| ferridriver_script::discover::resolve_extension(&asked.spec).ok());
  modules.extend(unloaded);
  modules.sort();
  modules.dedup();
  let types = types_of(config, args, &modules);
  let ok = errors.is_empty() && types.passed;

  if ui::json() {
    let extensions: Vec<_> = host.extensions().iter().map(described).collect();
    let errors: Vec<_> = errors
      .iter()
      .map(|(extension, problem)| serde_json::json!({ "extension": extension, "error": problem }))
      .collect();
    let report = serde_json::json!({
      "ok": ok,
      "extensions": extensions,
      "errors": errors,
      "types": { "checker": types.checker, "skipped": types.skipped, "diagnostics": types.diagnostics },
    });
    ui::stdoutln!("{}", serde_json::to_string_pretty(&report)?);
  } else {
    print_report(&host, &errors, &types);
  }
  let mut roots: Vec<PathBuf> = modules
    .iter()
    .filter_map(|module| module.parent().map(Path::to_path_buf))
    .collect();
  roots.sort();
  roots.dedup();
  Ok(Checked { ok, roots })
}

fn described(extension: &Extension) -> serde_json::Value {
  let declaration = extension.program.declaration();
  let named = |prefix: &str, name: &str| format!("{prefix}_{name}");
  let tools = declaration.tools.iter();
  let reporters = declaration.reporters.iter();
  serde_json::json!({
    "name": extension.name,
    "path": extension.path,
    "permissions": declaration.permissions,
    "tools": tools.map(|tool| named(&extension.name, &tool.name)).collect::<Vec<_>>(),
    "hooks": declaration.hooks.iter().map(|hook| hook.hook).collect::<Vec<_>>(),
    "reporters": reporters.map(|reporter| named(&extension.name, &reporter.name)).collect::<Vec<_>>(),
    "commands": declaration.commands.iter().map(|command| &command.name).collect::<Vec<_>>(),
    "modules": declaration.modules.keys().collect::<Vec<_>>(),
    "config": declaration.config,
    "test": declaration.test,
  })
}

fn print_report(host: &Host, errors: &[(String, String)], types: &typecheck::TypecheckOutcome) {
  ui::section("Extensions");
  for extension in host.extensions() {
    ui::say(&ui::list_item(&format!(
      "{}  {}",
      ui::bold(&extension.name),
      ui::path(&ui::short_path(&extension.path, 70))
    )));
    let described = described(extension);
    let permissions = described["permissions"].as_object();
    let asks = permissions.into_iter().flatten().map(|(name, granted)| match granted {
      serde_json::Value::Array(entries) => {
        let entries: Vec<&str> = entries.iter().filter_map(serde_json::Value::as_str).collect();
        format!("{name} {}", entries.join(", "))
      },
      _ => name.clone(),
    });
    let asks: Vec<String> = asks.collect();
    let asks = if asks.is_empty() {
      "nothing".to_owned()
    } else {
      asks.join("; ")
    };
    ui::say(&ui::sub_item(&format!("may: {asks}")));
    for kind in ["tools", "reporters", "commands", "modules"] {
      let names: Vec<&str> = described[kind]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .collect();
      if !names.is_empty() {
        ui::say(&ui::sub_item(&format!("{kind}: {}", names.join(", "))));
      }
    }
  }
  for (extension, problem) in errors {
    ui::say(&ui::list_item(&ui::failure(&format!("{extension}: {problem}"))));
  }
  ui::section("Types");
  match (&types.checker, &types.skipped) {
    (_, Some(why)) => ui::say(&ui::dim(&format!("  not checked: {why}"))),
    (checker, None) if types.passed => {
      ui::say(&format!("  no problems ({})", checker.as_deref().unwrap_or("tsc")));
    },
    _ => {
      for line in &types.diagnostics {
        ui::say(&format!("  {line}"));
      }
    },
  }
}

fn types_of(config: &FerridriverConfig, args: &cli::ExtCheckArgs, modules: &[PathBuf]) -> typecheck::TypecheckOutcome {
  if args.no_typecheck {
    return typecheck::TypecheckOutcome::skipped("--no-typecheck");
  }
  let Ok(scratch) = tempfile::tempdir() else {
    return typecheck::TypecheckOutcome::skipped("no temporary directory");
  };
  let packages: Vec<PathBuf> = modules
    .iter()
    .filter_map(|module| {
      let mut above = module.ancestors().skip(1);
      above
        .find(|dir| dir.join("package.json").is_file())
        .map(Path::to_path_buf)
    })
    .collect();
  // The one the bundler resolves with, so both agree on what an import means.
  let pinned = config.test.run.tsconfig.as_deref().map(|tsconfig| {
    let base = config.source_dir.clone().or_else(|| std::env::current_dir().ok());
    base.unwrap_or_default().join(tsconfig)
  });
  typecheck::run(
    modules,
    &packages,
    scratch.path(),
    pinned.as_deref(),
    args.inherit_compiler_options,
  )
}

async fn check_loop(config: &FerridriverConfig, args: &cli::ExtCheckArgs) -> anyhow::Result<()> {
  let mut sigterm = crate::commands::lifetime::Termination::new()?;
  let mut watched: Vec<PathBuf> = Vec::new();
  let mut watchers = Vec::new();
  loop {
    let checked = Box::pin(check_once(config, args)).await?;
    // An edit can bring in a module from somewhere else.
    if checked.roots != watched {
      watchers = watch(&checked.roots)?;
      watched = checked.roots;
    }
    ui::say(&format!(
      "\n{}  watching {} root(s) {}\n",
      ui::badge("ext dev", &console::Style::new().on_cyan().black()),
      ui::number(watchers.len()),
      ui::dim("(Ctrl-C to quit)")
    ));
    let changed = {
      let changes: Vec<_> = watchers.iter().map(|watcher| Box::pin(watcher.recv())).collect();
      tokio::select! {
        _ = tokio::signal::ctrl_c() => return Ok(()),
        () = sigterm.recv() => return Ok(()),
        (change, _, _) = futures::future::select_all(changes) => change,
      }
    };
    if changed.is_none() {
      return Ok(());
    }
    for watcher in &watchers {
      let _ = watcher.drain_deduped();
    }
  }
}

fn watch(roots: &[PathBuf]) -> anyhow::Result<Vec<ferridriver_test::watch::FileWatcher>> {
  let mut watchers = Vec::new();
  for root in roots {
    match ferridriver_test::watch::FileWatcher::new(root, &[], &[]) {
      Ok(watcher) => watchers.push(watcher),
      Err(error) => ui::note(&ui::warning(&format!(
        "cannot watch {}: {error}",
        ui::short_path(root, 60)
      ))),
    }
  }
  anyhow::ensure!(!watchers.is_empty(), "there is no directory to watch");
  Ok(watchers)
}
