//! What a project, a web server and the command line have beside what every test runner has.

use super::browser_opts::{BrowserConfig, ContextConfig, one_or_many_servers, optional_patterns};
use super::{MatcherDefaults, MocksConfig, ReadError, RunOverrides, RunProject, read_part};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How `updateSnapshots` changes a template written in a test. Playwright:
/// `updateSourceMethod`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateSourceMethod {
  /// Write a patch to apply later.
  #[default]
  Patch,
  /// Put both versions in the source, between merge conflict markers.
  #[serde(rename = "3way")]
  ThreeWay,
  Overwrite,
}

impl UpdateSourceMethod {
  /// The method a CLI value names.
  ///
  /// # Errors
  /// When the value is not one of Playwright's three methods.
  pub fn parse(value: &str) -> Result<Self, String> {
    match value {
      "patch" => Ok(Self::Patch),
      "3way" => Ok(Self::ThreeWay),
      "overwrite" => Ok(Self::Overwrite),
      other => Err(format!(
        "updateSourceMethod: expected one of 'overwrite', '3way', 'patch', got '{other}'"
      )),
    }
  }
}

/// Playwright's `build`. What it lists is left out of the transpilation
/// there. The bundler here compiles every file to bytecode, which leaves
/// what a plain JavaScript file does as it is, so the list changes nothing.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildConfig {
  pub external: Vec<String>,
}

/// ferridriver's own part of a project: the keys that [`RunProject`] keeps in its `other`, and its
/// `use` and `expect` as types.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectPart {
  #[serde(skip_serializing_if = "Option::is_none")]
  pub browser: Option<BrowserConfig>,
  /// Playwright's project-level `use` block — where a
  /// `...devices['iPhone 15']` spread lands.
  ///
  /// Merged on top of `browser.use`, this project's older spelling, so a
  /// project may write either and a project writing both gets the more
  /// specific one.
  #[serde(skip)]
  pub use_options: Option<ContextConfig>,
  /// Present or absent, like the `expect` it is of: a project's block takes
  /// the place of the config's whole.
  #[serde(skip)]
  pub matchers: Option<MatcherDefaults>,
  /// Servers started only when this project, or one that depends on it, runs.
  #[serde(deserialize_with = "one_or_many_servers", skip_serializing_if = "Vec::is_empty")]
  pub web_server: Vec<WebServerConfig>,
  /// Feature-file globs this project runs, overriding `[test].features`.
  ///
  /// A project's BDD corpus is a discovery of its own, not a subset of a
  /// shared one — which is why the runner takes a plan per project when
  /// any of these three is set.
  #[serde(deserialize_with = "optional_patterns", skip_serializing_if = "Option::is_none")]
  pub features: Option<Vec<String>>,
  /// Step-definition globs this project loads, overriding `[test].steps`.
  /// Two projects with different step graphs get different worker VMs.
  #[serde(deserialize_with = "optional_patterns", skip_serializing_if = "Option::is_none")]
  pub steps: Option<Vec<String>>,
  /// A Cucumber tag EXPRESSION selecting this project's scenarios —
  /// `@smoke and not @wip`, the same grammar `--tags` takes.
  ///
  /// Distinct from [`RunProject::tag`], which is a list of Playwright test
  /// tags that must ALL be present. Two tag-selected projects over one
  /// feature set is what this exists for.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub tags: Option<String>,
  /// Project-level declarative `ferrimock` mocks overriding `[test.mocks]`.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub mocks: Option<MocksConfig>,
}

impl ProjectPart {
  /// Read it out of `project`, with the keys that nobody claims.
  ///
  /// # Errors
  ///
  /// When a value is not one that its key takes.
  pub fn read(project: &RunProject) -> Result<(Self, Vec<String>), ReadError> {
    let (mut part, mut unknown) = read_part::<Self>(&serde_json::Value::Object(project.other.clone()))?;
    if let Some(used) = &project.use_options {
      let (used, _) = read_part(&serde_json::Value::Object(used.clone())).map_err(|error| error.within("use"))?;
      part.use_options = Some(used);
    }
    if let Some(expect) = &project.expect {
      let (matchers, others) = MatcherDefaults::read(expect).map_err(|error| error.within("expect"))?;
      unknown.extend(others.into_iter().map(|key| format!("expect.{key}")));
      part.matchers = Some(matchers);
    }
    Ok((part, unknown))
  }

  /// `project` with this for the part of it that is ferridriver's.
  ///
  /// # Errors
  ///
  /// When a value has no JSON, such as a number that is not finite.
  pub fn write(&self, mut project: RunProject) -> Result<RunProject, serde_json::Error> {
    if let serde_json::Value::Object(own) = serde_json::to_value(self)? {
      project.other.extend(own);
    }
    if let Some(used) = &self.use_options
      && let serde_json::Value::Object(used) = serde_json::to_value(used)?
    {
      project.use_options = Some(used);
    }
    if let Some(matchers) = &self.matchers {
      matchers.write(project.expect.get_or_insert_default())?;
    }
    Ok(project)
  }
}

/// Web server configuration -- matches Playwright's `webServer` option.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WebServerConfig {
  pub command: Option<String>,
  pub static_dir: Option<String>,
  pub url: Option<String>,
  pub port: u16,
  pub reuse_existing_server: bool,
  pub timeout: u64,
  pub cwd: Option<String>,
  #[serde(default)]
  pub env: BTreeMap<String, String>,
  pub spa: bool,
  pub stdout: Option<String>,
  pub stderr: Option<String>,
  pub ignore_https_errors: bool,
  pub name: Option<String>,
  pub graceful_shutdown: Option<GracefulShutdown>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GracefulShutdown {
  pub signal: String,
  pub timeout: u64,
}

impl Default for WebServerConfig {
  fn default() -> Self {
    Self {
      command: None,
      static_dir: None,
      url: None,
      port: 0,
      reuse_existing_server: false,
      timeout: 30_000,
      cwd: None,
      env: BTreeMap::new(),
      spa: false,
      stdout: None,
      stderr: None,
      ignore_https_errors: false,
      name: None,
      graceful_shutdown: None,
    }
  }
}

/// CLI overrides that take highest priority.
#[expect(
  clippy::struct_excessive_bools,
  reason = "each bool is an independent command-line flag with its own `--foo`; no two of them form one state"
)]
#[derive(Debug, Clone, Default)]
pub struct CliOverrides {
  /// What every test runner takes.
  pub run: RunOverrides,
  /// `--test-match` as patterns: a config's may be regular expressions too.
  pub test_match: Option<Vec<super::FilePattern>>,
  /// Explicit `--headless` / `--headed` choice. `None` leaves the
  /// config's value alone; a bool overrides it in EITHER direction, so
  /// `--headed` can win over a config that pins `headless = true`.
  pub headless_override: Option<bool>,
  pub config_path: Option<String>,
  /// UI mode: serve a localhost web app that lists tests, streams live
  /// results over a websocket, and re-runs on file changes or UI
  /// commands. Wins over `watch` when both are set.
  pub ui: bool,
  /// Port for the UI-mode server (`None` = ephemeral free port).
  pub ui_port: Option<u16>,
  pub update_source_method: Option<super::UpdateSourceMethod>,
  pub profile: Option<String>,
  /// `--quiet`: leave out what tests print.
  pub quiet: bool,
  pub video: Option<String>,
  pub trace: Option<String>,
  pub storage_state: Option<String>,
  pub fail_fast: bool,
  pub name: Option<String>,
  pub only_changed: Option<String>,
  pub browser: Option<String>,
  pub backend: Option<String>,
  pub transport: Option<ferridriver::options::ChromiumTransport>,
  pub channel: Option<String>,
  pub executable_path: Option<String>,
  /// `--connect` / `--auto-connect`: run against this browser instead of
  /// launching one.
  pub connect: Option<ferridriver::state::ConnectMode>,
  pub browser_args: Vec<String>,
  pub base_url: Option<String>,
  pub viewport_width: Option<i64>,
  pub viewport_height: Option<i64>,
  pub is_mobile: Option<bool>,
  pub has_touch: Option<bool>,
  pub color_scheme: Option<String>,
  pub locale: Option<String>,
  pub offline: Option<bool>,
  pub bypass_csp: Option<bool>,
  pub bdd_tags: Option<String>,
  pub bdd_dry_run: bool,
  /// `--strict` / `--no-strict`; `None` leaves the resolved config's value.
  pub bdd_strict: Option<bool>,
  pub bdd_fail_fast: bool,
  pub bdd_step_timeout: Option<u64>,
  pub bdd_order: Option<String>,
  pub bdd_language: Option<String>,
  /// JavaScript step-definition file globs (overrides `[test].steps`).
  pub bdd_steps: Vec<String>,
  /// `--world-parameters <JSON>`: overrides `[test].worldParameters`;
  /// parsed and exposed to scenarios as `this.parameters`.
  pub world_parameters: Option<String>,
  /// `--module-alias <specifier>=<native module>` (repeatable): merged
  /// on top of `[test].moduleAliases`.
  pub module_aliases: Vec<String>,
}
