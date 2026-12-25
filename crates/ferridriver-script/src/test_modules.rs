//! Modules that extensions put beside a suite: what a test realm loads before the
//! suite's own code, and the import specifiers they answer.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferrijs::js::{CatchResultExt as _, Ctx, Object, Value};
use ferrijs::modules::define::Module;

use crate::bindings::native_modules::{remember_provided_namespace, stage_provider, take_staged_provider};
use crate::bundle::CompiledBundle;
use crate::error::ScriptError;

/// What one extension puts beside the tests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestSide {
  /// The extension, for what is said of it.
  pub name: String,
  /// Its fixtures, steps and matchers.
  pub test: Option<PathBuf>,
  /// The import specifiers it answers, each with the module that does.
  pub modules: BTreeMap<String, PathBuf>,
}

/// A compiled module of a [`TestSide`].
#[derive(Debug, Clone)]
pub struct TestModule {
  pub extension: String,
  pub file: PathBuf,
  /// The specifier it is loaded under. Without one it is a `test` module.
  pub provides: Option<String>,
  pub bundle: Arc<CompiledBundle>,
}

/// What an import specifier is answered with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provided {
  pub extension: String,
  pub file: PathBuf,
  /// The other specifier its module goes by, when two name one file: a module is
  /// one instance, whichever way it is imported.
  pub alias_of: Option<String>,
}

/// Every specifier the extensions of this process answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProvidedModules(BTreeMap<String, Provided>);

impl ProvidedModules {
  /// Merge what the extensions answer. A specifier the runtime serves is not to be
  /// had, one that two want is an error, and the user's own `moduleAliases` win.
  ///
  /// # Errors
  ///
  /// Which extension claims what it may not.
  pub fn merge(
    sides: &[TestSide],
    aliased_by_user: &dyn Fn(&str) -> bool,
    reserved: &dyn Fn(&str) -> bool,
  ) -> Result<Self, String> {
    let mut merged: BTreeMap<String, Provided> = BTreeMap::new();
    for side in sides {
      let mut answering: BTreeMap<PathBuf, &str> = BTreeMap::new();
      for (specifier, file) in &side.modules {
        if reserved(specifier) {
          return Err(format!(
            "the extension `{}` answers `{specifier}`, which is ferridriver's own",
            side.name
          ));
        }
        if aliased_by_user(specifier) {
          continue;
        }
        if let Some(taken) = merged.get(specifier) {
          return Err(format!(
            "the extensions `{}` and `{}` both answer `{specifier}`",
            taken.extension, side.name
          ));
        }
        let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.clone());
        let alias_of = answering.get(&file).map(|first| (*first).to_owned());
        if alias_of.is_none() {
          answering.insert(file.clone(), specifier);
        }
        let provided = Provided {
          extension: side.name.clone(),
          file,
          alias_of,
        };
        merged.insert(specifier.clone(), provided);
      }
    }
    Ok(Self(merged))
  }

  #[must_use]
  pub fn get(&self, specifier: &str) -> Option<&Provided> {
    self.0.get(specifier)
  }

  pub fn iter(&self) -> impl Iterator<Item = (&str, &Provided)> {
    self
      .0
      .iter()
      .map(|(specifier, provided)| (specifier.as_str(), provided))
  }
}

/// Of the process, as the module aliases are: bundles are built and realms made in
/// many places, and all must give one answer to who serves a specifier.
static PROVIDED: std::sync::RwLock<Option<Arc<ProvidedModules>>> = std::sync::RwLock::new(None);

#[must_use]
pub fn provided_modules() -> Arc<ProvidedModules> {
  let held = PROVIDED.read().unwrap_or_else(std::sync::PoisonError::into_inner);
  held.clone().unwrap_or_default()
}

/// The name the module that answers `specifier` is loaded under.
#[must_use]
pub fn canonical_provided_name(specifier: &str) -> Option<String> {
  let provided = provided_modules();
  let answer = provided.get(specifier)?;
  Some(answer.alias_of.clone().unwrap_or_else(|| specifier.to_owned()))
}

/// Compile what the extensions put beside the tests, in the order it is to be
/// loaded: what answers an import goes first.
///
/// # Errors
///
/// When two answer one specifier, or a module does not compile.
pub async fn compile(sides: &[TestSide]) -> Result<Vec<TestModule>, ScriptError> {
  let users = crate::module_aliases();
  let aliased = |specifier: &str| users.iter().any(|(from, _)| from == specifier);
  let provided =
    ProvidedModules::merge(sides, &aliased, &crate::is_reserved_specifier).map_err(ScriptError::internal)?;
  // Before anything is compiled: what is served here stays out of every bundle.
  *PROVIDED.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::new(provided.clone()));
  if sides.iter().all(|side| side.test.is_none() && side.modules.is_empty()) {
    return Ok(Vec::new());
  }
  crate::bundle::mark_multi_graph_realm();

  let mut modules = Vec::new();
  for (specifier, answer) in provided.iter().filter(|(_, answer)| answer.alias_of.is_none()) {
    modules.push(compile_one(&answer.extension, &answer.file, Some(specifier)).await?);
  }
  for side in sides {
    if let Some(test) = &side.test {
      modules.push(compile_one(&side.name, test, None).await?);
    }
  }
  Ok(modules)
}

async fn compile_one(extension: &str, file: &Path, provides: Option<&str>) -> Result<TestModule, ScriptError> {
  let failed = |error: ScriptError| ScriptError {
    message: format!("the extension `{extension}`: {}", error.message),
    ..error
  };
  let file = std::fs::canonicalize(file)
    .map_err(|error| failed(ScriptError::internal(format!("{}: {error}", file.display()))))?;
  let root = file.parent().unwrap_or_else(|| Path::new("/"));
  // The name of a module is what an import of it finds, and what its frames in a
  // stack are looked up by, so no two may share one.
  let name = provides.map_or_else(|| format!("{}#test.js", file.display()), str::to_owned);
  let bundle = crate::bundle::bundle_and_compile_named(std::slice::from_ref(&file), root, &name)
    .await
    .map_err(failed)?;
  Ok(TestModule {
    extension: extension.to_owned(),
    file,
    provides: provides.map(str::to_owned),
    bundle: Arc::new(bundle),
  })
}

/// Load `modules` into a realm of tests. Every one has to evaluate: a suite that
/// ran without a fixture it names would only fail further from the cause.
pub(crate) async fn install(ctx: &Ctx<'_>, modules: &[TestModule]) -> Result<(), ScriptError> {
  for module in modules {
    if let Some(graph) = &module.bundle.graph {
      ferrijs::modules::stage_graph(ctx, graph);
    }
    if let Some(specifier) = &module.provides {
      stage_provider(ctx, specifier, Arc::clone(&module.bundle.bytecode));
    }
  }
  for module in modules {
    crate::bindings::call_site::register_bundle(ctx, module.bundle.mapper());
    evaluate(ctx, module).await.map_err(|error| ScriptError {
      message: format!("the extension `{}`: {}", module.extension, error.message),
      ..error
    })?;
  }
  Ok(())
}

async fn evaluate(ctx: &Ctx<'_>, module: &TestModule) -> Result<(), ScriptError> {
  let label = module.bundle.module_name.as_str();
  if let Some(specifier) = &module.provides {
    // One that an earlier one imports has been loaded by that import.
    let namespace: Object<'_> = if let Some(bytecode) = take_staged_provider(ctx, specifier) {
      let evaluated = ferrijs::eval_bytecode(ctx, &bytecode, label).await?;
      let namespace = evaluated.namespace().catch(ctx);
      namespace.map_err(|error| ScriptError::from_caught(ctx, error, label))?
    } else {
      let imported = async { Module::import(ctx, specifier.as_str())?.into_future().await }.await;
      imported
        .catch(ctx)
        .map_err(|error| ScriptError::from_caught(ctx, error, label))?
    };
    remember_provided_namespace(ctx, specifier, &namespace);
    return Ok(());
  }
  let evaluated = ferrijs::eval_bytecode(ctx, &module.bundle.bytecode, label).await?;
  let contributed = (|| {
    let fixtures: Value<'_> = evaluated.namespace()?.get("fixtures")?;
    match fixtures.as_object() {
      Some(fixtures) => crate::bindings::test::add_base_fixtures(ctx, fixtures),
      None => Ok(()),
    }
  })();
  contributed
    .catch(ctx)
    .map_err(|error| ScriptError::from_caught(ctx, error, label))
}

#[cfg(test)]
mod tests {
  use super::*;

  fn side(name: &str, modules: &[(&str, &str)]) -> TestSide {
    TestSide {
      name: name.to_owned(),
      test: None,
      modules: modules
        .iter()
        .map(|(specifier, file)| ((*specifier).to_owned(), PathBuf::from(file)))
        .collect(),
    }
  }

  fn merge(sides: &[TestSide]) -> Result<ProvidedModules, String> {
    ProvidedModules::merge(sides, &|specifier| specifier == "users-own", &|specifier| {
      specifier.starts_with("@playwright/")
    })
  }

  #[test]
  fn two_names_of_one_file_are_one_module() {
    let merged = merge(&[side(
      "shim",
      &[("vendor", "/a.ts"), ("vendor/sub", "/a.ts"), ("other", "/b.ts")],
    )])
    .unwrap();
    assert_eq!(merged.get("vendor").unwrap().alias_of, None);
    assert_eq!(merged.get("vendor/sub").unwrap().alias_of.as_deref(), Some("vendor"));
    assert_eq!(merged.get("other").unwrap().alias_of, None);
  }

  #[test]
  fn a_specifier_has_one_owner() {
    let both = merge(&[side("a", &[("vendor", "/a.ts")]), side("b", &[("vendor", "/b.ts")])]).unwrap_err();
    assert_eq!(both, "the extensions `a` and `b` both answer `vendor`");
    let own = merge(&[side("a", &[("@playwright/test", "/a.ts")])]).unwrap_err();
    assert!(own.contains("ferridriver's own"), "{own}");
    let merged = merge(&[side("a", &[("users-own", "/a.ts")])]).unwrap();
    assert_eq!(merged, ProvidedModules::default());
  }
}
