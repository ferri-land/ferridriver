//! `ferridriver config` — explain the configuration a run would see.
//!
//! It exists because the config system had no observable surface: the loader
//! picked files, resolved paths and discovered extensions entirely in
//! silence, so a dangling extension path or a config file that was never
//! being read looked identical to a working setup.
//!
//! The report answers one question per section: which files were read, what
//! they add up to, and which file set each key. [`doctor`] is the other half
//! — it takes the same resolution and asks whether it will actually work.

pub(crate) mod doctor;

use ferridriver_config::FerridriverConfig;
use ferridriver_config::layer::{self, LoadOptions};

use crate::cli::{self, EffectiveBrowser, effective_browser};
use crate::ui;

/// The load options a run with these global flags would use.
///
/// `--no-inherit` has to reach HERE too: `config` and `doctor` exist to
/// show what a run will actually use, and resolving the full stack while
/// the run resolves one file made them describe a setup nobody was going
/// to get.
/// The startup's own options, so this command explains the stack the run
/// would actually use — including a `.ts` layer, which needs the module
/// loader the startup already installed.
fn load_options(startup: &ferridriver_config::Startup) -> LoadOptions {
  startup.options().clone()
}

/// `ferridriver config`: show the layer stack and what each key
/// resolved to.
///
/// `defaults` is what the configured extensions give the config, already read by
/// startup's second pass.
/// Without them this command would answer "where did this value come
/// from" while omitting a whole layer.
pub(crate) fn run_config(
  startup: &ferridriver_config::Startup,
  defaults: Vec<(String, serde_json::Value)>,
  args: &cli::ConfigArgs,
) -> anyhow::Result<()> {
  let mut options = load_options(startup);
  options.extension_defaults = defaults;
  let resolved = layer::resolve(&options)?;
  let effective = effective_browser(&args.browser, &resolved.config.mcp)?;

  if args.resolved {
    // TOML is the canonical authoring format, but a merged document can
    // hold shapes TOML cannot express (a null from an explicit JSON
    // null); fall back rather than fail the command.
    let out = match (ui::json(), toml::to_string_pretty(&resolved.document)) {
      (false, Ok(text)) => text,
      _ => serde_json::to_string_pretty(&resolved.document)?,
    };
    ui::stdoutln!("{out}");
    return Ok(());
  }

  let specs = extension_report(&resolved.config);

  if ui::json() {
    let payload = serde_json::json!({
      "layers": resolved.layers,
      "warnings": resolved.warnings,
      "provenance": resolved
        .provenance
        .iter()
        .map(|(k, v)| (k.clone(), v.describe()))
        .collect::<std::collections::BTreeMap<_, _>>(),
      // Per-key contributor lists for the additive arrays, whose value is
      // the concatenation of several layers rather than any one layer's.
      "contributors": resolved
        .contributors
        .iter()
        .map(|(k, v)| (k.clone(), v.iter().map(layer::Origin::describe).collect::<Vec<_>>()))
        .collect::<std::collections::BTreeMap<_, _>>(),
      "effective": {
        "mcp": {
          "browser": {
            "browser": effective.browser.name(),
            "backend": effective.backend.name(),
            "headless": effective.headless,
            "backendFromCli": effective.backend_from_cli,
            "headlessFromCli": effective.headless_from_cli,
          },
        },
      },
      "extensions": specs,
      "document": resolved.document,
    });
    ui::stdoutln!("{}", serde_json::to_string_pretty(&payload)?);
    return Ok(());
  }

  print_human_report(&resolved, &effective, &specs);
  Ok(())
}

/// Where each extension is, or why it is not found, without loading it.
fn extension_report(config: &FerridriverConfig) -> Vec<serde_json::Value> {
  let extensions = config.named_extensions();
  let reported = extensions.iter().map(|extension| {
    let resolved = ferridriver_script::discover::resolve_extension(&extension.spec);
    serde_json::json!({
      "name": extension.name,
      "path": extension.spec.spec,
      "baseDir": extension.spec.base_dir,
      "module": resolved.as_ref().ok(),
      "error": resolved.err().map(|error| error.message),
      "allow": extension.allow,
    })
  });
  reported.collect()
}

fn print_human_report(resolved: &layer::Resolved, effective: &EffectiveBrowser, specs: &[serde_json::Value]) {
  print_layers(resolved);
  print_effective_browser(effective);
  print_extensions(specs);
  print_resolved_values(resolved);
  if !resolved.warnings.is_empty() {
    ui::section("Warnings");
    for w in &resolved.warnings {
      ui::say(&ui::warning(&format!("{}: {}", w.source, w.message)));
    }
  }
}

/// Which files were read, in the order they were folded.
fn print_layers(resolved: &layer::Resolved) {
  ui::section("Layers");
  if resolved.layers.is_empty() {
    ui::say(&ui::dim(
      "  none — running on built-in defaults; no ferridriver.{toml,yaml,yml,json} found",
    ));
    ui::next_steps(&[("write one", "ferridriver init".to_string())]);
    return;
  }
  let mut table = ui::Table::new(&["PRECEDENCE", "FILE"]).flex(1);
  for l in &resolved.layers {
    table.row([ui::dim(l.kind.label()), ui::path(&ui::short_path(&l.path, 90))]);
  }
  table.print(ui::width());
}

/// What a run with these flags would actually launch.
fn print_effective_browser(effective: &EffectiveBrowser) {
  ui::section("Effective browser");
  ui::say(&ui::kv_padded("browser", effective.browser.name(), 8));
  let from = |from_cli: bool, flag: &str| {
    if from_cli {
      ui::dim(&format!("  (from {flag})"))
    } else {
      String::new()
    }
  };
  ui::say(&ui::kv_padded(
    "backend",
    &format!(
      "{:?}{}",
      effective.backend,
      from(effective.backend_from_cli, "--backend")
    ),
    8,
  ));
  ui::say(&ui::kv_padded(
    "headless",
    &format!(
      "{}{}",
      effective.headless,
      from(effective.headless_from_cli, "--headless/--headed")
    ),
    8,
  ));
}

fn print_extensions(extensions: &[serde_json::Value]) {
  ui::section("Extensions");
  if extensions.is_empty() {
    ui::say(&ui::dim("  none configured"));
  }
  for extension in extensions {
    let text = |key: &str| extension[key].as_str().unwrap_or_default();
    ui::say(&ui::list_item(&ui::bold(text("name"))));
    let found = match extension["error"].as_str() {
      Some(error) => ui::failure(&format!("not found: {error}")),
      None => ui::path(&ui::short_path(std::path::Path::new(text("module")), 90)),
    };
    ui::say(&ui::sub_item(&found));
  }
}

/// Every key the fold produced, its value, and the file that set it.
fn print_resolved_values(resolved: &layer::Resolved) {
  ui::section("Resolved values");
  // Sources are named by file, because the question this column answers is
  // "which file set this" — but by file NAME, since the same two or three
  // absolute paths repeated down a column crowd out the values and the
  // Layers table above already maps each name to its full path. A name that
  // is not unique (two `ferridriver.toml`, one per layer) keeps its layer as
  // a prefix so it still identifies exactly one file.
  let name_of = |origin: &layer::Origin| match origin {
    layer::Origin::File(path) => file_label(path, &resolved.layers),
    other => other.describe(),
  };
  // The value is capped to what its column can hold, so the "(N chars)" mark
  // that says a value was cut is itself never cut off.
  let key_width = resolved.provenance.keys().map(String::len).max().unwrap_or(0);
  let from_width = resolved
    .provenance
    .values()
    .map(|o| name_of(o).len())
    .max()
    .unwrap_or(0)
    .max("FROM".len());
  let value_width = ui::width().saturating_sub(key_width + from_width + 4).max(24);
  let mut table = ui::Table::new(&["KEY", "VALUE", "FROM"]).flex(1);
  for (key, origin) in &resolved.provenance {
    let value = value_at(&resolved.document, key, value_width);
    // An appended array belongs to every layer that added to it; naming
    // only the last one sent people editing the wrong file.
    let source = match resolved.contributors.get(key) {
      Some(list) if list.len() > 1 => list.iter().map(name_of).collect::<Vec<_>>().join(" + "),
      _ => name_of(origin),
    };
    table.row([key.clone(), value, ui::dim(&source)]);
  }
  table.print(ui::width());
}

/// How one config file is named in the provenance column.
///
/// Its file name, unless another layer has the same one — a repository and a
/// working directory both holding a `ferridriver.toml` is the normal case —
/// in which case the layer it came from goes in front.
fn file_label(path: &std::path::Path, layers: &[layer::ConfigLayer]) -> String {
  let name = path
    .file_name()
    .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
  let same_name = layers.iter().filter(|l| l.path.file_name() == path.file_name()).count();
  if same_name > 1
    && let Some(layer) = layers.iter().find(|l| l.path == path)
  {
    return format!("{}:{name}", layer.kind.label());
  }
  name
}

/// Read a dotted key out of the merged document for display.
fn value_at(document: &serde_json::Value, dotted: &str, budget: usize) -> String {
  let mut current = document;
  for segment in dotted.split('.') {
    match current.get(segment) {
      Some(next) => current = next,
      None => return "?".to_string(),
    }
  }
  let rendered = current.to_string();
  // Instructions blocks and host-resolver rules are kilobytes long;
  // a report that scrolls them off the screen is not a report.
  //
  // `budget` is what the value column can actually hold, so the "(N chars)"
  // mark that says a value WAS cut is not itself cut off by the table.
  //
  // Truncated on a CHARACTER boundary: a byte slice panics the whole
  // command the moment a value carries a multi-byte character, which
  // server instructions and any non-ASCII path routinely do.
  let count = rendered.chars().count();
  let limit = budget.min(VALUE_DISPLAY_LIMIT);
  if count <= limit {
    return rendered;
  }
  let mark = format!("… ({count} chars)");
  let head: String = rendered
    .chars()
    .take(limit.saturating_sub(mark.chars().count()).max(8))
    .collect();
  format!("{head}{mark}")
}

/// Longest value `ferridriver config` prints in full, in characters, however
/// wide the terminal is.
const VALUE_DISPLAY_LIMIT: usize = 120;
