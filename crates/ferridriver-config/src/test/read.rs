//! Reading the `[test]` table into the two types that share it.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use super::{DEFAULT_EXPECT_TIMEOUT_MS, MatcherDefaults, ProjectPart, RunConfig, RunProject, TestConfig};

/// What is wrong with a config, and at which key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError {
  /// The way to the key, dots between: `projects.0.browser.headless`.
  pub path: String,
  pub message: String,
}

impl ReadError {
  /// The same of a part that stands under `key`.
  #[must_use]
  pub fn within(mut self, key: &str) -> Self {
    self.path = if self.path.is_empty() || self.path == "." {
      key.to_owned()
    } else {
      format!("{key}.{}", self.path)
    };
    self
  }
}

impl std::fmt::Display for ReadError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self.path.as_str() {
      "" | "." => f.write_str(&self.message),
      path => write!(f, "{path}: {}", self.message),
    }
  }
}

impl std::error::Error for ReadError {}

/// `value` as a `T`, and the keys that it does not claim.
pub(super) fn read_part<T: serde::de::DeserializeOwned>(value: &Value) -> Result<(T, Vec<String>), ReadError> {
  let mut unknown = Vec::new();
  let mut at = serde_path_to_error::Track::new();
  let tracked = serde_path_to_error::Deserializer::new(value, &mut at);
  // An `Option` on the way is a step of its own there, written `?`.
  match serde_ignored::deserialize(tracked, |path| unknown.push(path.to_string().replace(".?", ""))) {
    Ok(read) => Ok((read, unknown)),
    Err(error) => Err(ReadError {
      path: at.path().to_string(),
      message: error.to_string(),
    }),
  }
}

/// The fields of a [`TestConfig`] itself, read as they are declared.
struct OwnPart(Box<TestConfig>);

impl<'de> Deserialize<'de> for OwnPart {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    // What `serde(remote)` derives, and not the trait's, which reads both parts.
    TestConfig::deserialize(deserializer).map(|config| Self(Box::new(config)))
  }
}

/// Whether `key`, or something it is in, is among `keys`.
fn is_in(key: &str, keys: &[String]) -> bool {
  keys.iter().any(|known| {
    key
      .strip_prefix(known.as_str())
      .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
  })
}

fn read_own(table: &Value) -> Result<(Box<TestConfig>, Vec<String>), ReadError> {
  let (OwnPart(config), unknown) = read_part(table)?;
  Ok((config, unknown))
}

/// Settle the `use` of `project`, and answer the keys in it that nobody claims.
fn read_project(project: &mut RunProject) -> Result<Vec<String>, ReadError> {
  if let Some(used) = project.other.get("browser").and_then(|browser| browser.get("use"))
    && let Some(used) = used.as_object()
  {
    let mut used = used.clone();
    used.extend(project.use_options.take().unwrap_or_default());
    project.use_options = Some(used);
  }
  let (own, unknown) = ProjectPart::read(project)?;
  for (used, at) in [
    (own.use_options.as_ref(), "use"),
    (own.browser.as_ref().map(|browser| &browser.use_options), "browser.use"),
  ] {
    if let Some(used) = used {
      used.settled().map_err(|error| error.within(at))?;
    }
  }
  Ok(unknown)
}

impl TestConfig {
  /// Read the `[test]` table, with the keys in it that nobody claims.
  ///
  /// # Errors
  ///
  /// When a value is not one that its key takes.
  pub fn read(mut table: Value) -> Result<(Self, Vec<String>), ReadError> {
    if let Some(table) = table.as_object_mut() {
      // The names these shipped under first.
      for (old, new) in [("configGrep", "grep"), ("configGrepInvert", "grepInvert")] {
        if let Some(value) = table.remove(old) {
          table.entry(new).or_insert(value);
        }
      }
    }
    let mut unknown = Vec::new();
    let mut config = Self::read_parts(&table, &mut unknown)?;
    let used = table.pointer("/browser/use").and_then(Value::as_object);
    config.run.use_options = used.cloned().unwrap_or_default();
    if config.expect_timeout != DEFAULT_EXPECT_TIMEOUT_MS {
      config.run.expect.timeout.get_or_insert(config.expect_timeout);
    }
    let used = &config.browser.use_options;
    used.settled().map_err(|error| error.within("browser.use"))?;
    let (matchers, others) = MatcherDefaults::read(&config.run.expect).map_err(|error| error.within("expect"))?;
    config.matchers = matchers;
    unknown.extend(others.into_iter().map(|key| format!("expect.{key}")));
    for (index, project) in config.run.projects.iter_mut().enumerate() {
      let at = format!("projects.{index}");
      let others = read_project(project).map_err(|error| error.within(&at))?;
      unknown.extend(others.into_iter().map(|key| format!("{at}.{key}")));
    }
    unknown.sort_unstable();
    unknown.dedup();
    Ok((*config, unknown))
  }

  /// The runner's part of `table` and ferridriver's own, put together. What neither claims goes
  /// into `unknown`.
  fn read_parts(table: &Value, unknown: &mut Vec<String>) -> Result<Box<Self>, ReadError> {
    let (mut config, not_own) = read_own(table)?;
    let (run, not_run) = read_part::<Box<RunConfig>>(table)?;
    let default = std::mem::replace(&mut config.run, *run);
    if table.get("reporter").is_none() {
      config.run.reporter = default.reporter;
    }
    if table.get("testIgnore").is_none() {
      config.run.test_ignore = default.test_ignore;
    }
    let of_neither = not_run
      .iter()
      .filter(|key| is_in(key, &not_own))
      .chain(not_own.iter().filter(|key| is_in(key, &not_run)));
    unknown.extend(of_neither.cloned());
    Ok(config)
  }

  /// The table that [`Self::read`] reads this from.
  ///
  /// # Errors
  ///
  /// When a value has no JSON, such as a number that is not finite.
  pub fn write(&self) -> Result<Map<String, Value>, serde_json::Error> {
    let mut run = self.run.clone();
    self.matchers.write(&mut run.expect)?;
    let mut table = match serde_json::to_value(run)? {
      Value::Object(table) => table,
      _ => Map::new(),
    };
    // Kept under `browser`.
    table.remove("use");
    if let Value::Object(own) = Self::serialize(self, serde_json::value::Serializer)? {
      table.extend(own);
    }
    Ok(table)
  }
}

impl<'de> Deserialize<'de> for TestConfig {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    let table = Value::deserialize(deserializer)?;
    Self::read(table).map(|(config, _)| config).map_err(D::Error::custom)
  }
}

impl Serialize for TestConfig {
  fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
    self.write().map_err(serde::ser::Error::custom)?.serialize(serializer)
  }
}
