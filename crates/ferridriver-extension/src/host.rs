//! Every extension of one configuration.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use ferridriver_config::NamedExtension;
use rustc_hash::FxHashMap;
use serde_json::Value as Json;

use crate::declaration::ToolDeclaration;
use crate::error::{Error, Result};
use crate::instance::{Calling, Instance};
use crate::permissions::{Grant, Permissions};
use crate::program::Program;

/// An extension under the name the user gave it.
#[derive(Debug)]
pub struct Extension {
  pub name: String,
  pub path: PathBuf,
  pub program: Program,
}

/// A tool as others call it: `<extension>_<tool>`.
#[derive(Debug, Clone, Copy)]
pub struct Tool<'a> {
  pub extension: &'a Extension,
  pub declaration: &'a ToolDeclaration,
}

impl Tool<'_> {
  #[must_use]
  pub fn name(&self) -> String {
    format!("{}_{}", self.extension.name, self.declaration.name)
  }
}

/// The extensions that loaded, why the others did not, and the realms of those
/// that were called. Each session has realms of its own.
#[derive(Debug, Default)]
pub struct Host {
  extensions: Vec<Extension>,
  failures: Vec<(String, String)>,
  /// By session, then by extension.
  instances: Mutex<FxHashMap<String, FxHashMap<String, Arc<Instance>>>>,
}

impl Host {
  /// Load them all. One that fails is among the [`Self::failures`]. With `strict`
  /// none runs programs or touches files, whatever it was granted.
  pub async fn load(configured: &[NamedExtension], strict: bool) -> Self {
    let loading = configured.iter().map(|extension| load(extension, strict));
    let mut host = Self::default();
    for (configured, loaded) in configured.iter().zip(futures::future::join_all(loading).await) {
      match loaded {
        Ok(extension) => host.extensions.push(extension),
        Err(message) => host.failures.push((configured.name.clone(), message)),
      }
    }
    host
  }

  #[must_use]
  pub fn extensions(&self) -> &[Extension] {
    &self.extensions
  }

  /// The name of each extension that did not load, and why.
  #[must_use]
  pub fn failures(&self) -> &[(String, String)] {
    &self.failures
  }

  pub fn tools(&self) -> impl Iterator<Item = Tool<'_>> {
    self.extensions.iter().flat_map(|extension| {
      let tools = extension.program.declaration().tools.iter();
      tools.map(move |declaration| Tool { extension, declaration })
    })
  }

  #[must_use]
  pub fn tool(&self, name: &str) -> Option<Tool<'_>> {
    // No extension has an underscore in its name.
    let (extension, tool) = name.split_once('_')?;
    self
      .tools()
      .find(|known| known.extension.name == extension && known.declaration.name == tool)
  }

  /// Call the tool `name` in the realm its extension has for `session`.
  ///
  /// # Errors
  ///
  /// As [`Instance::call`] does.
  pub async fn call(&self, session: &str, name: &str, input: Json, calling: &Calling) -> Result<Json> {
    let tool = self.tool(name).ok_or_else(|| Error::NoSuchTool {
      extension: name.split('_').next().unwrap_or_default().to_owned(),
      tool: name.to_owned(),
    })?;
    let instance = self.instance(session, tool.extension);
    instance.call(&tool.declaration.name, input, calling).await
  }

  pub(crate) fn instance(&self, session: &str, extension: &Extension) -> Arc<Instance> {
    let mut instances = self.instances.lock().unwrap_or_else(PoisonError::into_inner);
    let of_session = instances.entry(session.to_owned()).or_default();
    let instance = of_session
      .entry(extension.name.clone())
      .or_insert_with(|| Arc::new(Instance::new(&extension.program)));
    Arc::clone(instance)
  }

  /// Drop the realms of the sessions that are `gone`, and with them all that runs there.
  pub fn forget(&self, gone: impl Fn(&str) -> bool) {
    let mut instances = self.instances.lock().unwrap_or_else(PoisonError::into_inner);
    instances.retain(|session, _| !gone(session));
  }
}

async fn load(configured: &NamedExtension, strict: bool) -> std::result::Result<Extension, String> {
  let path = module_of(configured)?;
  let grant = match &configured.allow {
    Some(allow) => Grant::Only(allow.clone()),
    None if is_own(&path, &configured.spec.base_dir) => Grant::Asked,
    None => Grant::Only(Permissions::default()),
  };
  let program = Program::load(&path, &grant, configured.settings.clone()).await;
  let program = program.map_err(|error| match &error {
    Error::NotGranted { .. } => format!("{error}. Grant it in `[extensions.{}]` with `allow`", configured.name),
    _ => error.to_string(),
  })?;
  let asked = &program.declaration().permissions;
  if strict && (asked.files() || !asked.run.is_empty()) {
    return Err("it runs programs or touches files, which the strict sandbox lets no extension do".to_owned());
  }
  Ok(Extension {
    name: configured.name.clone(),
    path,
    program,
  })
}

fn module_of(configured: &NamedExtension) -> std::result::Result<PathBuf, String> {
  let (resolved, errors) = ferridriver_script::discover::resolve_extensions(std::slice::from_ref(&configured.spec));
  if let Some((_, error)) = errors.into_iter().next() {
    return Err(error.message);
  }
  let mut modules = resolved.into_iter().flat_map(|found| found.files);
  match (modules.next(), modules.next()) {
    (Some(module), None) => Ok(module.path),
    (None, _) => Err(format!("`{}` has no module", configured.spec.spec)),
    (Some(_), Some(_)) => Err(format!(
      "`{}` has more than one module, and an extension is one: name it",
      configured.spec.spec
    )),
  }
}

/// Whether the module is of the project that configures it: below the directory of
/// the config by its real path, and not installed there by a package manager.
fn is_own(module: &Path, project: &Path) -> bool {
  let (Ok(module), Ok(project)) = (module.canonicalize(), project.canonicalize()) else {
    return false;
  };
  let installed = module
    .components()
    .any(|part| part == Component::Normal("node_modules".as_ref()));
  module.starts_with(project) && !installed
}
