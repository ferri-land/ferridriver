//! What the bundler and the engine say of the test files, as the reports show it.

use std::path::Path;

use ferridriver_test::loads::{Load, Loads};
use ferrijs_test::LoadReport;
use ferrijs_test::loads::{Cost, ModuleLoad, PackageLoad};
use rustc_hash::FxHashMap;

/// So many of a kind are shown.
const SHOWN: usize = 100;
/// So many packages and modules of one test file.
const PARTS: usize = 10;

fn load(name: String, cost: &Cost) -> Load {
  Load {
    name,
    modules: cost.modules,
    transform_ms: cost.transform_ms,
    bytecode_ms: cost.bytecode_ms,
    evaluate_ms: cost.evaluate_ms,
    ..Load::default()
  }
}

fn took(load: &Load) -> f64 {
  load.transform_ms + load.bytecode_ms + load.evaluate_ms
}

fn slowest(mut loads: Vec<Load>, count: usize) -> Vec<Load> {
  loads.sort_by(|a, b| took(b).total_cmp(&took(a)).then_with(|| a.name.cmp(&b.name)));
  loads.truncate(count);
  loads
}

fn packages(modules: &[ModuleLoad]) -> Vec<Load> {
  let mut packages: FxHashMap<&str, Load> = FxHashMap::default();
  for module in modules {
    let Some(name) = &module.package else { continue };
    let package = packages
      .entry(name)
      .or_insert_with(|| load(name.clone(), &Cost::default()));
    package.modules += module.cost.modules;
    package.transform_ms += module.cost.transform_ms;
    package.bytecode_ms += module.cost.bytecode_ms;
    package.evaluate_ms += module.cost.evaluate_ms;
  }
  packages.into_values().collect()
}

/// `report` with its paths as they are from `cwd`.
pub(crate) fn of(report: &LoadReport, cwd: &Path) -> Loads {
  let shown = |path: &Path| {
    path
      .strip_prefix(cwd)
      .unwrap_or(path)
      .to_string_lossy()
      .replace('\\', "/")
  };
  let module = |module: &ModuleLoad| Load {
    imported_by: module.imported_by.as_deref().map(shown),
    ..load(shown(&module.path), &module.cost)
  };
  let package = |package: &PackageLoad| load(package.name.clone(), &package.cost);
  let files = report.files.iter().map(|file| {
    // The modules of a package are in the package.
    let own = file
      .slowest
      .iter()
      .filter(|part| part.package.is_none() && part.path != file.file);
    let parts = file.packages.iter().map(package).chain(own.map(module));
    Load {
      parts: slowest(parts.collect(), PARTS),
      ..load(shown(&file.file), &file.cost)
    }
  });
  Loads {
    compile_ms: report.compile_ms,
    evaluate_ms: report.evaluate_ms,
    modules: report.modules.len(),
    cached: report.modules.iter().map(|module| module.cost.cached).sum(),
    slowest: report.modules.iter().take(SHOWN).map(module).collect(),
    packages: slowest(packages(&report.modules), SHOWN),
    files: slowest(files.collect(), SHOWN),
  }
}
