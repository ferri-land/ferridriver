//! Every extension of one configuration.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use ferridriver_config::NamedExtension;
use ferridriver_script::{TestSide, ToolCall, ToolHost};
use rustc_hash::FxHashMap;
use serde_json::Value as Json;

use crate::declaration::ToolDeclaration;
use crate::error::{Error, Result};
use crate::instance::{Calling, Instance};
use crate::lock::Lock;
use crate::permissions::{Grant, Permissions};
use crate::program::Program;
use crate::realm::Resources;

/// An extension under the name the user gave it.
#[derive(Debug)]
pub struct Extension {
  pub name: String,
  pub path: PathBuf,
  pub program: Program,
  /// Of the project that configures it, and not installed there.
  pub own: bool,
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

/// What a host gives its extensions, and how far it lets them go.
#[derive(Debug, Clone, Default)]
pub struct Setup {
  /// None runs programs or touches files, whatever it was granted.
  pub strict: bool,
  pub resources: Resources,
  /// Installed extensions load as this file has them, once it exists.
  pub lock: Option<PathBuf>,
}

/// The extensions that loaded, why the others did not, and the realms of those
/// that were called. Each session has realms of its own.
#[derive(Debug, Default)]
pub struct Host {
  setup: Setup,
  extensions: Vec<Extension>,
  failures: Vec<(String, String)>,
  /// By session, then by extension.
  instances: Mutex<FxHashMap<String, FxHashMap<String, Arc<Instance>>>>,
}

impl Host {
  /// Load them all. One that fails is among the [`Self::failures`].
  pub async fn load(configured: &[NamedExtension], setup: Setup) -> Self {
    let loading = configured.iter().map(|extension| load(extension, setup.strict));
    let loaded = futures::future::join_all(loading).await;
    let mut host = Self {
      setup,
      ..Self::default()
    };
    let lock = host.setup.lock.as_deref().map_or(Ok(None), Lock::read);
    for (configured, loaded) in configured.iter().zip(loaded) {
      let loaded = match loaded {
        Ok(extension) if !extension.own => held_to(&lock, extension).await,
        loaded => loaded,
      };
      let known = |name: &str| host.extensions.iter().any(|known| known.name == name);
      match loaded {
        Ok(extension) if known(&extension.name) => {
          let problem = "another extension goes by this name".to_owned();
          host.failures.push((extension.name, problem));
        },
        Ok(extension) => host.extensions.push(extension),
        Err(message) => {
          let name = configured.name.clone().unwrap_or_else(|| configured.spec.spec.clone());
          host.failures.push((name, message));
        },
      }
    }
    host
  }

  /// The host itself, when all of them loaded.
  ///
  /// # Errors
  ///
  /// Which did not, and why.
  pub fn complete(self) -> std::result::Result<Self, String> {
    if self.failures.is_empty() {
      return Ok(self);
    }
    let problems = self
      .failures
      .iter()
      .map(|(name, problem)| format!("extension {name}: {problem}"));
    Err(problems.collect::<Vec<_>>().join("\n"))
  }

  /// Defaults for the config, with the extension each is from.
  #[must_use]
  pub fn config_defaults(&self) -> Vec<(String, Json)> {
    let declared = self.extensions.iter().filter_map(|extension| {
      let config = extension.program.declaration().config.clone()?;
      Some((extension.name.clone(), config))
    });
    declared.collect()
  }

  /// What a realm of scripts has of them: their tools.
  #[must_use]
  pub fn for_scripts(self: &Arc<Self>) -> ferridriver_script::Extensions {
    ferridriver_script::Extensions {
      tools: (!self.extensions.is_empty()).then(|| Arc::clone(self) as Arc<dyn ToolHost>),
      ..Default::default()
    }
  }

  /// What a realm of tests has of them: their tools, and what they put beside the
  /// tests.
  ///
  /// # Errors
  ///
  /// When a module of theirs does not compile, or two answer one import.
  pub async fn for_tests(self: &Arc<Self>) -> std::result::Result<ferridriver_script::Extensions, String> {
    let sides: Vec<TestSide> = self.extensions.iter().map(Extension::test_side).collect();
    let modules = ferridriver_script::test_modules::compile(&sides).await;
    let modules = modules.map_err(|error| error.message)?;
    Ok(ferridriver_script::Extensions {
      test: modules.into(),
      ..self.for_scripts()
    })
  }

  /// Write down what the installed extensions are now, and say how many.
  ///
  /// # Errors
  ///
  /// When a module of one cannot be read, or the file cannot be written.
  pub async fn write_lock(&self, path: &Path) -> std::result::Result<usize, String> {
    let mut locked = std::collections::BTreeMap::new();
    for extension in self.extensions.iter().filter(|extension| !extension.own) {
      locked.insert(extension.name.clone(), crate::lock::locked(extension).await?);
    }
    let count = locked.len();
    Lock::of(locked).write(path)?;
    Ok(count)
  }

  /// Run a command of an extension with the words that follow it.
  ///
  /// # Errors
  ///
  /// When there is no such command, the words are not what it takes, or it fails.
  pub async fn command(&self, extension: &str, name: &str, words: Vec<String>) -> std::result::Result<Json, String> {
    let known = self.extensions.iter().find(|known| known.name == extension);
    let known = known.ok_or_else(|| {
      let names: Vec<&str> = self.extensions.iter().map(|known| known.name.as_str()).collect();
      format!("there is no extension `{extension}`; there are: {}", names.join(", "))
    })?;
    let commands = &known.program.declaration().commands;
    let index = commands.iter().position(|command| command.name == name);
    let index = index.ok_or_else(|| {
      let names: Vec<&str> = commands.iter().map(|command| command.name.as_str()).collect();
      format!("`{extension}` has no command `{name}`; it has: {}", names.join(", "))
    })?;
    let instance = self.instance("command", known);
    match &commands[index].input {
      Some(schema) => {
        let usage = |problem: String| format!("{problem}\n\n{}", crate::words::usage(extension, &commands[index]));
        let input = crate::words::read(schema, words.clone()).map_err(usage)?;
        let words = Some(("args", Json::from(words)));
        instance.command(index, ("input", input), words).await
      },
      None => instance.command(index, ("args", Json::from(words)), None).await,
    }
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
      .or_insert_with(|| Arc::new(Instance::with(&extension.program, &self.setup.resources)));
    Arc::clone(instance)
  }

  /// Drop the realms of the sessions that are `gone`, and with them all that runs there.
  pub fn forget(&self, gone: impl Fn(&str) -> bool) {
    let mut instances = self.instances.lock().unwrap_or_else(PoisonError::into_inner);
    instances.retain(|session, _| !gone(session));
  }
}

impl Extension {
  /// Every module it names: its own, and those beside the tests.
  #[must_use]
  pub fn modules(&self) -> Vec<PathBuf> {
    let TestSide { test, modules, .. } = self.test_side();
    let named = test.into_iter().chain(modules.into_values());
    let named = named.map(|module| module.canonicalize().unwrap_or(module));
    std::iter::once(self.path.clone()).chain(named).collect()
  }

  fn test_side(&self) -> TestSide {
    let declaration = self.program.declaration();
    let root = self.path.parent().unwrap_or_else(|| Path::new("/"));
    let modules = declaration.modules.iter();
    TestSide {
      name: self.name.clone(),
      test: declaration.test.as_ref().map(|test| root.join(test)),
      modules: modules
        .map(|(specifier, module)| (specifier.clone(), root.join(module)))
        .collect(),
    }
  }
}

impl ToolHost for Host {
  fn names(&self) -> Vec<String> {
    self.tools().map(|tool| tool.name()).collect()
  }

  fn call(
    &self,
    call: ToolCall,
  ) -> futures::future::BoxFuture<'_, std::result::Result<Json, ferridriver_script::ScriptError>> {
    Box::pin(async move {
      let calling = Calling {
        page: call.page,
        cancel: None,
      };
      let failed = |message: String| ferridriver_script::ScriptError::named("ExtensionError", message);
      let ToolCall {
        name, input, session, ..
      } = call;
      if !self.hears_of_tool(&name) {
        let answer = Self::call(self, &session, &name, input, &calling).await;
        return answer.map_err(|error| failed(error.to_string()));
      }
      self.before_tool(&session, &name, &input).await.map_err(failed)?;
      let begun = std::time::Instant::now();
      let answer = Self::call(self, &session, &name, input.clone(), &calling).await;
      self
        .after_tool(&session, &name, &input, answer.is_ok(), begun.elapsed())
        .await;
      answer.map_err(|error| failed(error.to_string()))
    })
  }
}

async fn load(configured: &NamedExtension, strict: bool) -> std::result::Result<Extension, String> {
  let path = ferridriver_script::discover::resolve_extension(&configured.spec).map_err(|error| error.message)?;
  let own = is_own(&path, &configured.spec.base_dir);
  let grant = match &configured.allow {
    Some(allow) => Grant::Only(allow.clone()),
    None if own => Grant::Asked,
    None => Grant::Only(Permissions::default()),
  };
  let program = Program::load(&path, &grant, configured.settings.clone()).await;
  let program = program.map_err(|error| match &error {
    Error::NotGranted { extension, .. } => {
      let name = configured.name.as_ref().unwrap_or(extension);
      format!("{error}. Grant it in `[extensions.{name}]` with `allow`")
    },
    _ => error.to_string(),
  })?;
  if let Some(asked) = asked_by_the_loader(program.declaration().config.as_ref()) {
    return Err(format!(
      "its `config` sets `{asked}`, which decides how extensions are found and compiled"
    ));
  }
  let asked = &program.declaration().permissions;
  if strict && (asked.files() || !asked.run.is_empty()) {
    return Err("it runs programs or touches files, which the strict sandbox lets no extension do".to_owned());
  }
  Ok(Extension {
    name: configured
      .name
      .clone()
      .unwrap_or_else(|| program.declaration().name.clone()),
    path,
    program,
    own,
  })
}

/// `extension`, if the lock has it as it is.
async fn held_to(
  lock: &std::result::Result<Option<Lock>, String>,
  extension: Extension,
) -> std::result::Result<Extension, String> {
  let lock = match lock {
    Ok(Some(lock)) => lock,
    Ok(None) => return Ok(extension),
    Err(problem) => return Err(problem.clone()),
  };
  match lock.difference(&extension.name, &crate::lock::locked(&extension).await?) {
    Some(difference) => Err(difference),
    None => Ok(extension),
  }
}

/// The key of its config, if any, that was read before it could be.
fn asked_by_the_loader(config: Option<&Json>) -> Option<&'static str> {
  let config = config?.as_object()?;
  ["extensions", "bundler", "scripting"]
    .into_iter()
    .find(|key| config.contains_key(*key))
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
