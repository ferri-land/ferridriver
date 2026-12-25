//! An extension that was read, checked and may be run.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferridriver::url_matcher::UrlMatcher;
use ferrijs::{CompiledModule, ScriptError};
use serde_json::Value as Json;

use crate::declaration::Declaration;
use crate::error::{Error, Result};
use crate::permissions::Grant;
use crate::realm::{self, Plan};

/// What every [`Instance`](crate::Instance) of an extension shares.
#[derive(Debug, Clone)]
pub struct Program {
  pub(crate) shared: Arc<Shared>,
}

pub(crate) struct Shared {
  pub(crate) declaration: Declaration,
  pub(crate) module: CompiledModule,
  pub(crate) root: PathBuf,
  pub(crate) settings: Json,
  /// By the order of the tools. One without a schema of its own library is
  /// checked here.
  pub(crate) inputs: Vec<Option<jsonschema::Validator>>,
  pub(crate) outputs: Vec<Option<jsonschema::Validator>>,
  /// By the order of the commands, as [`Self::inputs`] of the tools.
  pub(crate) commands: Vec<Option<jsonschema::Validator>>,
  /// The URLs of each hook's filter.
  pub(crate) urls: Vec<Vec<UrlMatcher>>,
}

impl std::fmt::Debug for Shared {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Shared")
      .field("declaration", &self.declaration)
      .field("root", &self.root)
      .finish_non_exhaustive()
  }
}

impl Program {
  /// Compile the extension whose module is `entry` and read what it declares, in
  /// a realm that has nothing.
  ///
  /// # Errors
  ///
  /// When it does not compile, declares something that makes no sense, asks for
  /// more than `grant` has, or its settings are not what it takes.
  pub async fn load(entry: &Path, grant: &Grant, settings: Json) -> Result<Self> {
    let label = entry.display().to_string();
    let failed = |error: ScriptError| Error::Load {
      extension: label.clone(),
      error,
    };
    let entry = std::path::absolute(entry).map_err(|error| failed(ScriptError::internal(error.to_string())))?;
    let root = entry.parent().unwrap_or_else(|| Path::new("/")).to_path_buf();
    let registry = realm::registry().map_err(|message| failed(ScriptError::internal(message)))?;
    let bundler = ferridriver_script::bundle::bundler_over(registry);
    let module = bundler
      .compile(std::slice::from_ref(&entry), &root, "extension.js")
      .await
      .map_err(failed)?;
    let definition = match Box::pin(Plan::bare(&label, &root, false).start(&module)).await {
      Ok((_, definition)) => definition,
      // Its module may import what is for files, before it could say that it needs them.
      Err(refused) => match Box::pin(Plan::bare(&label, &root, true).start(&module)).await {
        Ok((_, definition)) if definition.declaration.permissions.files() => definition,
        _ => return Err(refused),
      },
    };
    let declaration = definition.declaration;

    let missing = grant.missing(&declaration.permissions);
    let extension = declaration.name.clone();
    if !missing.is_empty() {
      return Err(Error::NotGranted { extension, missing });
    }
    let wrong = |message: String| Error::Declaration {
      extension: extension.clone(),
      message,
    };
    if let Some(schema) = &declaration.settings {
      let validator = jsonschema::validator_for(schema).map_err(|error| wrong(format!("settings: {error}")))?;
      if let Some(problem) = problems(&validator, &settings) {
        return Err(wrong(format!("its settings are wrong: {problem}")));
      }
    }
    let validates = definition.handlers.iter().map(|handler| handler.validate.is_some());
    let inputs = declaration.tools.iter().zip(validates).map(|(tool, own)| {
      let Some(schema) = tool.input.as_ref().filter(|_| !own) else {
        return Ok(None);
      };
      let validator = jsonschema::validator_for(schema);
      validator
        .map(Some)
        .map_err(|error| wrong(format!("tools.{}.input: {error}", tool.name)))
    });
    let inputs = inputs.collect::<Result<_>>()?;
    let outputs = declaration.tools.iter().map(|tool| {
      let validator = tool.output.as_ref().map(jsonschema::validator_for).transpose();
      validator.map_err(|error| wrong(format!("tools.{}.output: {error}", tool.name)))
    });
    let outputs = outputs.collect::<Result<_>>()?;
    let own = definition.commands.iter().map(|handler| handler.validate.is_some());
    let commands = declaration.commands.iter().zip(own).map(|(command, own)| {
      let schema = command.input.as_ref().filter(|_| !own);
      let validator = schema.map(jsonschema::validator_for).transpose();
      validator.map_err(|error| wrong(format!("commands.{}.input: {error}", command.name)))
    });
    let commands = commands.collect::<Result<_>>()?;
    let urls = declaration.hooks.iter().map(|hook| {
      let globs = hook.filter.urls.iter().map(UrlMatcher::glob);
      let globs = globs.collect::<std::result::Result<_, _>>();
      globs.map_err(|error| wrong(format!("hooks.{}.filter: {error}", hook.hook.name())))
    });
    let urls = urls.collect::<Result<_>>()?;
    Ok(Self {
      shared: Arc::new(Shared {
        declaration,
        module,
        root,
        settings,
        inputs,
        outputs,
        commands,
        urls,
      }),
    })
  }

  #[must_use]
  pub fn declaration(&self) -> &Declaration {
    &self.shared.declaration
  }
}

/// What is wrong with `value`, if anything.
pub(crate) fn problems(validator: &jsonschema::Validator, value: &Json) -> Option<String> {
  let problems: Vec<String> = validator
    .iter_errors(value)
    .map(|error| match error.instance_path().as_str() {
      "" => error.to_string(),
      place => format!("{place}: {error}"),
    })
    .collect();
  (!problems.is_empty()).then(|| problems.join("; "))
}
