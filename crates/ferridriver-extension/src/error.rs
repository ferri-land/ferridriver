//! What can go wrong with an extension.

use ferrijs::ScriptError;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
  /// It does not compile, or its module throws.
  #[error("{extension}: {}", shown(.error))]
  Load { extension: String, error: ScriptError },
  /// What it says about itself makes no sense.
  #[error("{extension}: {message}")]
  Declaration { extension: String, message: String },
  /// It asks for more than it was granted.
  #[error("{extension} asks for what it was not granted: {}", .missing.join(", "))]
  NotGranted { extension: String, missing: Vec<String> },
  /// It says one thing where it has no authority and another where it has.
  #[error("{extension} declares something else once it is running")]
  Changed { extension: String },
  #[error("{extension} has no tool `{tool}`")]
  NoSuchTool { extension: String, tool: String },
  #[error("{tool}: {message}")]
  Input { tool: String, message: String },
  /// A tool returned something else than it says it does.
  #[error("{tool} returned what its `output` does not allow: {message}")]
  Output { tool: String, message: String },
  /// A tool threw, or ran out of time or memory.
  #[error("{tool}: {}", shown(.error))]
  Tool { tool: String, error: ScriptError },
}

pub(crate) fn shown(error: &ScriptError) -> String {
  match &error.name {
    Some(name) => format!("{name}: {}", error.message),
    None => error.message.clone(),
  }
}
