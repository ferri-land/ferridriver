//! What only one kind of test needs: feature files, and tests written in Rust.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::browser_opts::one_or_many_patterns;

/// `[test.bdd]`: how feature files run. Which there are, `testMatch` says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[expect(
  clippy::struct_excessive_bools,
  reason = "each bool is an independent key of the config schema; enums would change the wire format"
)]
pub struct BddConfig {
  /// JavaScript and TypeScript files that define steps.
  #[serde(deserialize_with = "one_or_many_patterns")]
  pub steps: Vec<String>,
  /// The scenarios to run, as a tag expression: `@smoke and not @wip`.
  pub tags: Option<String>,
  /// The Gherkin dialect of files that name none.
  pub language: Option<String>,
  /// Whether a step that is undefined or pending fails its scenario.
  pub strict: bool,
  /// Match steps with their definitions and run none.
  pub dry_run: bool,
  /// What one step may take, in ms. As long as its scenario if unset.
  pub step_timeout: Option<u64>,
  /// Of the scenarios that fail, those to run again, as a tag expression.
  pub retry_tags: Option<String>,
  /// What becomes of a scenario with a step nothing defines.
  pub missing_steps: MissingSteps,
  /// A `Given`, `When` or `Then` definition is for steps with that keyword
  /// only, `And` and `But` counting as the one before. `defineStep` is for all.
  pub match_keywords: bool,
  /// Whether ferridriver's own Rust step library (and any
  /// inventory-registered step in the running binary) is part of the
  /// registry a JS/TS step suite runs against. A step of the suite goes
  /// before one of these.
  pub builtin_steps: bool,
  /// How long a JS/TS step VM lives: module state, and `BeforeAll` /
  /// `AfterAll`, start fresh with each one.
  pub isolate: BddIsolation,
  /// How a Scenario Outline row is titled when neither a
  /// `# title-format:` comment, the Examples' name nor the scenario's
  /// name names a column. Unset falls through to `Example #<_index_>`.
  pub examples_title_format: Option<String>,
  /// JSON exposed to every scenario as `this.parameters` (and to a
  /// `setWorldConstructor` ctor). `Null` is `{}`.
  pub world_parameters: serde_json::Value,
  /// Which scenarios come first. `shuffle` is for a random order.
  pub order: BddOrder,
}

impl Default for BddConfig {
  fn default() -> Self {
    Self {
      steps: Vec::new(),
      tags: None,
      language: None,
      strict: true,
      dry_run: false,
      step_timeout: None,
      retry_tags: None,
      missing_steps: MissingSteps::default(),
      match_keywords: false,
      builtin_steps: true,
      isolate: BddIsolation::default(),
      examples_title_format: None,
      world_parameters: serde_json::Value::Null,
      order: BddOrder::default(),
    }
  }
}

impl BddConfig {
  /// This with the keys of a project's own `bdd` table over it.
  ///
  /// # Errors
  ///
  /// When a value is not one that its key takes.
  pub fn with(&self, own: &serde_json::Map<String, serde_json::Value>) -> Result<Self, serde_json::Error> {
    let mut table = serde_json::to_value(self)?;
    if let Some(table) = table.as_object_mut() {
      table.extend(own.iter().map(|(key, value)| (key.clone(), value.clone())));
    }
    serde_json::from_value(table)
  }
}

/// What becomes of a scenario with a step nothing defines, `missingSteps` of
/// `playwright-bdd`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MissingSteps {
  /// The run does not start.
  FailOnGen,
  /// The scenario fails when it gets there.
  #[default]
  FailOnRun,
  /// The scenario is to be fixed, and not run.
  SkipScenario,
}

/// How long a BDD step VM lives (`[test.bdd] isolate`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BddIsolation {
  /// One VM per worker for every file it runs, as cucumber-js shares one
  /// process.
  #[default]
  Worker,
  /// One VM per feature file, as `WebdriverIO`'s cucumber framework gives
  /// each spec file a worker process.
  Feature,
  /// One VM per scenario, as `WebdriverIO` does once a suite splits every
  /// scenario into a spec file of its own to run them in parallel.
  Scenario,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BddOrder {
  /// As they are written.
  #[default]
  Defined,
  /// The last one first, as Cucumber's `--order reverse`.
  Reverse,
}

/// `[test.rust]`: the tests that Cargo builds. That the table is there has every run include
/// them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RustConfig {
  /// Packages to test. Those of the whole workspace if none are named.
  #[serde(deserialize_with = "one_or_many_patterns")]
  pub packages: Vec<String>,
  /// Test targets to run. Every one that has browser tests if none are named.
  #[serde(deserialize_with = "one_or_many_patterns")]
  pub targets: Vec<String>,
  /// Cargo features to build with.
  #[serde(deserialize_with = "one_or_many_patterns")]
  pub features: Vec<String>,
  /// The Cargo profile to build with. `test` if unset.
  pub profile: Option<String>,
  /// Environment variables for Cargo and the tests.
  pub env: BTreeMap<String, String>,
}

/// `shuffle`: whether tests run in a random order, and which.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Shuffle {
  Enabled(bool),
  Seed(u64),
  Named(String),
}

impl Shuffle {
  /// The seed of the order, a new one where none is given. `None` leaves the order as it is.
  #[must_use]
  pub fn seed(&self) -> Option<String> {
    match self {
      Self::Enabled(false) => None,
      Self::Seed(seed) => Some(seed.to_string()),
      Self::Named(seed) if !seed.is_empty() => Some(seed.clone()),
      Self::Enabled(true) | Self::Named(_) => Some(new_seed()),
    }
  }
}

fn new_seed() -> String {
  let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
  now.map_or(0, |since| since.subsec_nanos()).to_string()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_project_says_only_what_differs() {
    let base = BddConfig {
      steps: vec!["steps/*.ts".into()],
      strict: false,
      ..BddConfig::default()
    };
    let own = serde_json::json!({ "tags": "@smoke" });
    let merged = base.with(own.as_object().expect("a table")).expect("valid");
    assert_eq!(merged.tags.as_deref(), Some("@smoke"));
    assert_eq!((merged.steps, merged.strict), (base.steps, false));
  }

  #[test]
  fn a_run_is_shuffled_by_a_seed() {
    let shuffle = |text: &str| serde_json::from_str::<Shuffle>(text).expect("valid").seed();
    assert_eq!(shuffle("7").as_deref(), Some("7"));
    assert_eq!(shuffle("\"abc\"").as_deref(), Some("abc"));
    assert_eq!(shuffle("false"), None);
    assert!(shuffle("true").is_some());
  }
}
