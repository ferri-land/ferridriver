//! Test runner configuration types.
//!
//! Loaded from the `[test]` table of the unified `ferridriver.toml`. What any test runner is
//! configured with is `ferrijs-test-runner`'s [`RunConfig`]; the types here add what needs a
//! browser, or is ferridriver's own: `use`, recordings, web servers, BDD, mocks. Both read the
//! one table, and a key is unknown when neither claims it.
//!
//! Programmatic suite-scoped hook functions (`before_all` / `after_all`) live
//! on a separate `TestHooks` struct, which the runner takes beside the config.

mod browser_opts;
mod expect;
mod media;
mod project;
mod read;
#[cfg(test)]
mod tests;

pub use crate::browser::{ViewportConfig, ViewportOverride};
pub use browser_opts::*;
use browser_opts::{one_or_many_patterns, one_or_many_servers};
pub use expect::*;
pub use ferrijs_test_runner::config::{
  CaptureGitInfo, CliOverrides as RunOverrides, DEFAULT_EXPECT_TIMEOUT_MS, ExpectConfig as RunExpect, FilePattern,
  ProjectConfig as RunProject, RegExpPattern, ReportSlowTestsConfig, ReporterConfig, Retries, RetryRule, RetryStrategy,
  ShardArg, StringOrList, TestConfig as RunConfig, TestLocation, ToPassConfig, UpdateSnapshotsMode, default_workers,
  parse_workers,
};
pub use media::*;
pub use project::*;
pub use read::ReadError;
use read::read_part;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

// ── Declarative mocks config ────────────────────────────────────────────────

/// Action taken by declarative `[test.mocks]` when no `ferrimock` rule matches
/// an intercepted request.
///
/// Accepts:
/// - String shorthands: `"continue"`, `"abort"`, or an HTTP status string (`"404"`)
/// - Integer HTTP status code: `404`
/// - Table form: `{ status = 404, body = "not found" }`,
///   `{ mode = "abort", reason = "connectionrefused" }`, or `{ mode = "continue" }`
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum MockNotFoundConfig {
  /// Fall back to the next route handler or live network (default).
  #[default]
  Continue,
  /// Abort the unmatched request with an optional CDP error reason.
  Abort { reason: Option<String> },
  /// Fulfill the unmatched request with an HTTP status code and optional body.
  Status { status: i32, body: Option<String> },
}

impl Serialize for MockNotFoundConfig {
  fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap as _;
    match self {
      Self::Continue => serializer.serialize_str("continue"),
      Self::Abort { reason: None } => serializer.serialize_str("abort"),
      Self::Abort { reason: Some(reason) } => {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("mode", "abort")?;
        map.serialize_entry("reason", reason)?;
        map.end()
      },
      Self::Status { status, body } => {
        let len = if body.is_some() { 2 } else { 1 };
        let mut map = serializer.serialize_map(Some(len))?;
        map.serialize_entry("status", status)?;
        if let Some(body) = body {
          map.serialize_entry("body", body)?;
        }
        map.end()
      },
    }
  }
}

impl<'de> Deserialize<'de> for MockNotFoundConfig {
  fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    use serde::de::Error as _;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct TableRepr {
      mode: Option<String>,
      reason: Option<String>,
      status: Option<i32>,
      body: Option<String>,
    }

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Repr {
      Str(String),
      Code(i32),
      Table(TableRepr),
    }

    match Repr::deserialize(deserializer)? {
      Repr::Str(s) => match s.trim() {
        "continue" => Ok(Self::Continue),
        "abort" => Ok(Self::Abort { reason: None }),
        other => match other.parse::<i32>() {
          Ok(status) if (100..=599).contains(&status) => Ok(Self::Status { status, body: None }),
          _ => Err(D::Error::custom(format!(
            "invalid notFound value '{other}': expected \"continue\", \"abort\", an HTTP status code, or {{ status, body? }}"
          ))),
        },
      },
      Repr::Code(status) => {
        if (100..=599).contains(&status) {
          Ok(Self::Status { status, body: None })
        } else {
          Err(D::Error::custom(format!(
            "invalid notFound HTTP status code {status}: expected 100..=599"
          )))
        }
      },
      Repr::Table(t) => match t.mode.as_deref() {
        Some("continue") => {
          if t.reason.is_some() || t.status.is_some() || t.body.is_some() {
            return Err(D::Error::custom(
              "notFound with mode = \"continue\" does not accept reason, status, or body",
            ));
          }
          Ok(Self::Continue)
        },
        Some("abort") => {
          if t.status.is_some() || t.body.is_some() {
            return Err(D::Error::custom(
              "notFound with mode = \"abort\" does not accept status or body",
            ));
          }
          Ok(Self::Abort { reason: t.reason })
        },
        Some("status") | None => {
          let Some(status) = t.status else {
            return Err(D::Error::custom(
              "notFound table must specify `status` (or `mode = \"continue\" | \"abort\"`)",
            ));
          };
          if t.reason.is_some() {
            return Err(D::Error::custom("notFound with `status` does not accept `reason`"));
          }
          if !(100..=599).contains(&status) {
            return Err(D::Error::custom(format!(
              "invalid notFound HTTP status code {status}: expected 100..=599"
            )));
          }
          Ok(Self::Status { status, body: t.body })
        },
        Some(other) => Err(D::Error::custom(format!(
          "invalid notFound mode '{other}': expected \"continue\", \"abort\", or \"status\""
        ))),
      },
    }
  }
}

/// Declarative in-process `ferrimock` configuration (`[test.mocks]` or
/// per-project `[[test.projects]]` overrides).
///
/// Reuses `ferrimock` directories and files (`.yaml`, `.yml`, `.json`, `.har`,
/// `.har.gz`, `.har.zip`, including `world:`, `machines:`, `ws:`, `mcp:`,
/// `ai:`) mounted onto every test's browser context with zero per-test
/// boilerplate.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MocksConfig {
  /// Path to a `ferrimock` directory of declarative mock/HAR/schema files (e.g. `./mocks`).
  pub dir: Option<PathBuf>,
  /// List of declarative mock files or HAR archives (`.yaml`, `.yml`, `.json`,
  /// `.har`, `.har.gz`, `.har.zip`).
  pub files: Vec<PathBuf>,
  /// Optional glob URL pre-filter (e.g. `"**/api/**"`). Non-matching requests
  /// bypass browser interception completely.
  pub url: Option<String>,
  /// Action taken when no mock matches an intercepted request. Defaults to
  /// `"continue"` (fall through to the next route handler or real network).
  pub not_found: Option<MockNotFoundConfig>,
  /// Optional HAR recorded latency replay toggle. `None` uses `ferrimock`'s default.
  pub preserve_latency: Option<bool>,
  /// Record unmatched requests for diagnostics (`false` by default).
  pub track_unmatched: bool,
}

impl MocksConfig {
  /// Returns `true` when neither `dir` nor any `files` are configured.
  #[must_use]
  pub fn is_empty(&self) -> bool {
    self.dir.is_none() && self.files.is_empty()
  }

  /// Validate fields whose constraints cannot be expressed solely by types.
  ///
  /// # Errors
  ///
  /// Returns an error if `url` is empty or not a valid glob, or if `not_found`
  /// carries an HTTP status code outside `100..=599`.
  pub fn validate(&self) -> Result<(), String> {
    if let Some(raw_url) = self.url.as_deref() {
      let glob = raw_url.trim();
      if glob.is_empty() {
        return Err("`url` glob filter must not be empty".to_string());
      }
      ferridriver::UrlMatcher::glob(glob).map_err(|e| format!("invalid `url` glob '{glob}': {e}"))?;
    }
    if let Some(MockNotFoundConfig::Status { status, .. }) = &self.not_found
      && !(100..=599).contains(status)
    {
      return Err(format!(
        "invalid `notFound` HTTP status code {status}: expected 100..=599"
      ));
    }
    Ok(())
  }

  /// Return a copy with relative `dir` and `files` resolved against `base_dir`
  /// when present. Already-absolute paths are preserved unchanged.
  #[must_use]
  pub fn resolved_against(&self, base_dir: Option<&Path>) -> Self {
    let mut resolved = self.clone();
    if let Some(base) = base_dir {
      resolved.dir = resolved.dir.map(|p| resolve_mock_path(base, &p));
      resolved.files = resolved
        .files
        .into_iter()
        .map(|p| resolve_mock_path(base, &p))
        .collect();
    }
    resolved
  }
}

fn resolve_mock_path(base: &Path, path: &Path) -> PathBuf {
  if let Some(raw) = path.to_str()
    && raw.starts_with('~')
  {
    return PathBuf::from(shellexpand::tilde(raw).into_owned());
  }
  if path.as_os_str().is_empty() || path.is_absolute() || path.has_root() {
    path.to_path_buf()
  } else {
    crate::layer::normalize_path(&base.join(path))
  }
}

// ── Test config ─────────────────────────────────────────────────────────────

/// `stableCheck`: how long a pointer action watches an element's box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StableCheck {
  #[default]
  Playwright,
  Frame,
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

/// How long a BDD step VM lives (`[test] isolate`).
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

/// What the command line sets over the config and over every project in it,
/// Playwright's `ConfigCLIOverrides` (`common/config.ts`).
#[derive(Debug, Clone, Default)]
pub struct CommandLine {
  pub timeout: Option<u64>,
  pub retries: Option<Retries>,
  pub output_dir: Option<PathBuf>,
  pub fully_parallel: Option<bool>,
  /// Repeats the projects that were asked for, not the ones they depend on.
  pub repeat_each: Option<u32>,
  /// What one BDD step may take, within its scenario's timeout.
  pub step_timeout: Option<u64>,
  pub trace: Option<TraceMode>,
  pub video: Option<VideoMode>,
  /// The `use` options that have a flag.
  pub use_options: ContextConfig,
}

/// The `[test]` table.
#[expect(
  clippy::struct_excessive_bools,
  reason = "each bool is an independent key of the config schema; enums would change the wire format"
)]
#[derive(Clone, Serialize, Deserialize)]
#[serde(remote = "Self", default, rename_all = "camelCase")]
pub struct TestConfig {
  /// What every test runner has: files, projects, workers, retries, reporters.
  #[serde(skip)]
  pub run: RunConfig,
  /// What [`Self::run`]'s `expect` says of ferridriver's own matchers.
  #[serde(skip)]
  pub matchers: MatcherDefaults,
  /// Files that run as plain scripts rather than test files: each is one
  /// test whose body is the file's own top-level code, with `page`,
  /// `context`, `browser`, `request`, `expect` and `test` in scope.
  pub script_match: Vec<String>,
  /// ferridriver's flat spelling of `expect.timeout`, kept because it
  /// shipped first. `[test.expect] timeout` wins where both are set.
  pub expect_timeout: u64,
  pub browser: BrowserConfig,
  pub base_url: Option<String>,
  /// What the command line asks for, over this config and its projects.
  #[serde(skip)]
  pub command_line: Box<CommandLine>,
  #[serde(deserialize_with = "one_or_many_patterns")]
  pub features: Vec<String>,
  /// JavaScript step-definition file globs. Loaded into the shared
  /// `QuickJS` engine (cucumber-js `import`/`require` equivalent).
  #[serde(deserialize_with = "one_or_many_patterns")]
  pub steps: Vec<String>,
  pub tags: Option<String>,
  pub dry_run: bool,
  pub fail_fast: bool,
  /// The older spelling of `use: { screenshot: 'only-on-failure' }`.
  /// Folded into [`Self::screenshot`] by [`Self::apply_use_options`].
  pub screenshot_on_failure: bool,
  /// Playwright's `use: { screenshot }`, resolved. Written here rather
  /// than read out of the `use` bag so every consumer asks one place.
  ///
  /// Deliberately WITHOUT a field-level `#[serde(default)]`: the
  /// container's `default` fills a missing field from
  /// `TestConfig::default()`, which is `only-on-failure`, while a field
  /// default would fill it from `ScreenshotOption::default()`, which is
  /// `off` — silently disabling the failure screenshot for every config
  /// that does not spell the key.
  pub screenshot: ScreenshotOption,
  #[serde(default)]
  pub video: VideoConfig,
  #[serde(default)]
  pub trace: TraceMode,
  #[serde(default)]
  pub storage_state: Option<String>,
  #[serde(default, deserialize_with = "one_or_many_servers")]
  pub web_server: Vec<WebServerConfig>,
  #[serde(default)]
  pub update_source_method: UpdateSourceMethod,
  #[serde(default)]
  pub build: BuildConfig,
  pub strict: bool,
  /// How a Scenario Outline row is titled when neither a
  /// `# title-format:` comment, the Examples' name nor the scenario's
  /// name names a column. `playwright-bdd`'s `examplesTitleFormat`;
  /// unset falls through to `Example #<_index_>`.
  #[serde(default)]
  pub examples_title_format: Option<String>,
  /// Whether ferridriver's own Rust step library (and any
  /// inventory-registered step in the running binary) is part of the
  /// registry a JS/TS step suite runs against.
  ///
  /// On by default. A step of the suite goes before one of these.
  pub builtin_steps: bool,
  /// What one BDD step may take, in ms. As long as its scenario if unset.
  #[serde(default)]
  pub step_timeout: Option<u64>,
  /// A tag expression: of the scenarios that fail, those to run again.
  #[serde(default)]
  pub retry_tag_filter: Option<String>,
  /// A `Given`, `When` or `Then` definition is for steps with that keyword
  /// only, `And` and `But` counting as the one before. `defineStep` is for all.
  pub match_keywords: bool,
  /// What becomes of a scenario with a step nothing defines.
  pub missing_steps: MissingSteps,
  /// How long a JS/TS step VM lives: module state, and `BeforeAll` /
  /// `AfterAll`, start fresh with each one.
  pub isolate: BddIsolation,
  pub order: String,
  pub language: Option<String>,
  /// Cucumber `--world-parameters`: JSON exposed to every scenario as
  /// `this.parameters` (and to a `setWorldConstructor` ctor). `Null` ⇒
  /// `{}`. CLI `--world-parameters` overrides this.
  #[serde(default)]
  pub world_parameters: serde_json::Value,
  pub profiles: BTreeMap<String, serde_json::Value>,
  #[serde(default)]
  pub has_bdd: bool,
  /// How many browser contexts each worker keeps pre-created ahead of the
  /// test that will use them.
  ///
  /// A context and its first page cost a renderer process, about 33ms on
  /// Chromium. Creating the next test's while the current one runs hides
  /// that. Each test still gets a fresh context of its own, so isolation is
  /// unchanged.
  ///
  /// Unset, it is 1 for Chromium and `WebKit` and 0 for the others. On 18
  /// cores, 216 short tests with a page went from 14.5s to 7.3s with one
  /// worker, and from 2.4s to 2.0s with 18, for a tenth more memory. Firefox
  /// starts a page with more work of its own: short tests gained 7%, and a
  /// long suite lost as much.
  #[serde(default)]
  pub context_prewarm: Option<u32>,
  /// Give each test a context the previous test on its worker has
  /// finished with, emptied, instead of a new one.
  ///
  /// A new context costs a renderer process, about 40ms of wall clock
  /// and 95ms of CPU per test on Chromium; an emptied one about 3ms.
  /// Emptied means its document, history, cookies, permissions, HTTP
  /// cache and the storage of every origin it visited are gone, and
  /// nothing the previous test set on its page or context carries over.
  /// A context made with a proxy or given `httpCredentials` is not
  /// reused, as the browser cannot take either back. What does carry
  /// over is credentials a page put in a URL itself
  /// (`http://user:pass@host`), which the browser caches for that
  /// server; off by default for that reason. Chromium only; the other
  /// browsers keep creating contexts.
  #[serde(default)]
  pub context_reuse: bool,
  /// How a pointer action (`click`, `hover`, `tap`, `check`) decides the
  /// element has stopped moving.
  ///
  /// `playwright`, the default, is Playwright's own check: the box in one
  /// animation frame against the box in the next, 17 to 33ms at 60Hz for
  /// every such action. `frame` compares the box the action starts with
  /// against the next frame's, watching it for at least 8ms: 8 to 17ms.
  /// A document with an animation in flight still gets the Playwright
  /// check. What `frame` can miss and Playwright would catch is an
  /// element moved from a timer that fires less often than every 8ms.
  #[serde(default)]
  pub stable_check: StableCheck,
  /// Declarative in-process `ferrimock` mocks mounted onto every test context.
  #[serde(default)]
  pub mocks: Option<MocksConfig>,
}

impl Default for TestConfig {
  fn default() -> Self {
    Self {
      run: RunConfig {
        // `testMatch` stays empty: the consuming CLI (TS or Rust) supplies
        // language-appropriate defaults when the user does not.
        test_ignore: vec!["**/node_modules/**".into(), "**/target/**".into()],
        reporter: vec![ReporterConfig::named("terminal")],
        ..RunConfig::default()
      },
      matchers: MatcherDefaults::default(),
      script_match: Vec::new(),
      expect_timeout: DEFAULT_EXPECT_TIMEOUT_MS,
      browser: BrowserConfig::default(),
      base_url: None,
      command_line: Box::default(),
      features: Vec::new(),
      steps: Vec::new(),
      tags: None,
      dry_run: false,
      fail_fast: false,
      screenshot_on_failure: true,
      screenshot: ScreenshotOption {
        mode: ScreenshotMode::OnlyOnFailure,
        ..ScreenshotOption::default()
      },
      video: VideoConfig::default(),
      trace: TraceMode::Off,
      storage_state: None,
      web_server: Vec::new(),
      update_source_method: UpdateSourceMethod::default(),
      build: BuildConfig::default(),
      strict: true,
      examples_title_format: None,
      builtin_steps: true,
      step_timeout: None,
      retry_tag_filter: None,
      match_keywords: false,
      missing_steps: MissingSteps::default(),
      isolate: BddIsolation::Worker,
      order: "defined".into(),
      language: None,
      world_parameters: serde_json::Value::Null,
      profiles: BTreeMap::new(),
      has_bdd: false,
      context_prewarm: None,
      stable_check: StableCheck::default(),
      context_reuse: false,
      mocks: None,
    }
  }
}

impl std::fmt::Debug for TestConfig {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("TestConfig")
      .field("run", &self.run)
      .field("browser", &self.browser)
      .finish_non_exhaustive()
  }
}

impl TestConfig {
  /// [`Self::context_prewarm`], or what suits the run. With
  /// [`Self::context_reuse`] the next test's context is the one in use now.
  #[must_use]
  pub fn contexts_ahead(&self) -> u32 {
    let suits = match self.browser.browser.as_str() {
      "chromium" | "webkit" => true,
      // Chromium, unless the protocol is one of another browser's.
      "auto" => !matches!(self.browser.backend.as_str(), "juggler" | "bidi" | "webdriver"),
      _ => false,
    };
    self
      .context_prewarm
      .unwrap_or_else(|| u32::from(suits && !self.context_reuse))
  }

  /// Every `use` key no built-in option claims, across the config
  /// block and every project's — sorted and deduplicated.
  ///
  /// One test plan serves every project, so a key only one project
  /// sets still has to be understood when the plan is built.
  #[must_use]
  pub fn open_use_keys(&self) -> Vec<String> {
    let mut keys: Vec<String> = self.browser.use_options.extra.keys().cloned().collect();
    for project in &self.run.projects {
      let Ok((project, _)) = ProjectPart::read(project) else {
        continue;
      };
      let used = project.browser.map(|browser| browser.use_options);
      for used in used.into_iter().chain(project.use_options) {
        keys.extend(used.extra.into_keys());
      }
    }
    keys.sort_unstable();
    keys.dedup();
    keys
  }

  /// Effective declarative mock configuration with relative `dir`/`files`
  /// paths resolved against [`RunConfig::config_dir`] when present.
  ///
  /// Returns `None` when no mocks are configured or when `mocks` has neither
  /// `dir` nor any `files`.
  #[must_use]
  pub fn resolved_mocks(&self) -> Option<MocksConfig> {
    self
      .mocks
      .as_ref()
      .filter(|mocks| !mocks.is_empty())
      .map(|mocks| mocks.resolved_against(self.run.config_dir.as_deref()))
  }

  /// Resolve the `use` keys Playwright spells there and ferridriver
  /// spells at the top of `[test]`.
  ///
  /// The `use` bag wins where it speaks — it is the per-project spelling
  /// and the top-level key is not — and the resolved value is written
  /// into the top-level field so every consumer keeps asking one place.
  pub fn apply_use_options(&mut self) {
    let used = self.browser.use_options.clone();
    let launch = used.launch_options.unwrap_or_default();
    if let Some(headless) = used.headless.or(launch.headless) {
      self.browser.headless = headless;
      self.browser.headless_override = Some(headless);
    }
    if let Some(channel) = used.channel.or(launch.channel) {
      self.browser.channel = Some(channel);
    }
    if launch.executable_path.is_some() {
      self.browser.executable_path = launch.executable_path;
    }
    if launch.slow_mo.is_some() {
      self.browser.slow_mo = launch.slow_mo;
    }
    if let Some(ref url) = used.base_url {
      self.base_url = Some(url.clone());
    }
    if let Some(ref trace) = used.trace {
      self.trace = trace.mode;
    }
    if let Some(ref video) = used.video {
      self.video.mode = video.mode;
      if let Some(ref size) = video.size {
        self.video.width = Some(u32::try_from(size.width.max(0)).unwrap_or(u32::MAX));
        self.video.height = Some(u32::try_from(size.height.max(0)).unwrap_or(u32::MAX));
      }
    }
    match used.screenshot {
      Some(ref screenshot) => self.screenshot = screenshot.clone(),
      // `screenshotOnFailure` predates the `use` key and says the same
      // thing in a boolean; it applies only while nothing spells the
      // mode itself.
      None if !self.screenshot_on_failure => self.screenshot.mode = ScreenshotMode::Off,
      None => {},
    }
    self.screenshot_on_failure = self.screenshot.mode != ScreenshotMode::Off;
  }

  /// Put [`Self::command_line`] over the config, as it goes over each project
  /// once that is merged.
  pub fn apply_command_line(&mut self) {
    let line = (*self.command_line).clone();
    let run = &mut self.run;
    run.timeout = line.timeout.unwrap_or(run.timeout);
    run.fully_parallel = line.fully_parallel.unwrap_or(run.fully_parallel);
    if let Some(retries) = line.retries {
      run.retries = retries;
    }
    if let Some(output_dir) = line.output_dir {
      run.output_dir = output_dir;
    }
    let used = &mut self.browser.use_options;
    merge_context(used, &line.use_options);
    // A mode alone: what else the config says about recording stays.
    if let Some(mode) = line.trace {
      used.trace.get_or_insert_default().mode = mode;
    }
    if let Some(mode) = line.video {
      used.video.get_or_insert_default().mode = mode;
    }
  }

  /// How often each test runs, unless its project is only depended on.
  #[must_use]
  pub fn repetitions(&self) -> u32 {
    self.command_line.repeat_each.unwrap_or(self.run.repeat_each)
  }

  /// What one BDD step may take, in ms.
  #[must_use]
  pub fn step_timeout(&self) -> u64 {
    let given = self.command_line.step_timeout.or(self.step_timeout);
    given.unwrap_or(self.run.timeout)
  }

  /// This config with a spec's own `use` keys over its own, for the
  /// options that belong to a worker and its browser.
  ///
  /// # Errors
  ///
  /// When a value is not one its key takes.
  pub fn with_worker_options(&self, options: &serde_json::Value) -> Result<Self, serde_json::Error> {
    let used: ContextConfig = serde::Deserialize::deserialize(options)?;
    let mut merged = self.clone();
    merge_context(&mut merged.browser.use_options, &used);
    merged.browser.apply_use_engine();
    merged.browser.normalize();
    merged.apply_use_options();
    Ok(merged)
  }

  /// Create a new config with project overrides merged on top.
  ///
  /// Follows Playwright's merge semantics: project fields override base config
  /// when present, `browser`/`use` config is deep-merged, and the project name
  /// is stored in metadata for reporter access.
  ///
  /// # Errors
  ///
  /// When ferridriver's part of the project has a value that its key does not
  /// take. A project that was read from a config has been checked for that.
  pub fn merge_project(&self, project: &RunProject) -> Result<Box<Self>, ReadError> {
    let (own, _) = ProjectPart::read(project)?;
    let mut merged = Box::new(self.clone());
    merged.run = self.run.merge_project(project);
    merged.expect_timeout = merged.run.expect.timeout_ms();
    if let Some(matchers) = own.matchers {
      merged.matchers = matchers;
    }
    if let Some(patterns) = own.features {
      merged.features = patterns;
    }
    if let Some(patterns) = own.steps {
      merged.steps = patterns;
    }
    if own.tags.is_some() {
      merged.tags = own.tags;
    }
    if let Some(ref browser) = own.browser {
      merge_project_browser(&mut merged.browser, browser);
    }
    if let Some(ref used) = own.use_options {
      merge_context(&mut merged.browser.use_options, used);
    }
    if own.mocks.is_some() {
      merged.mocks = own.mocks;
    }
    if let Some(ref mocks) = merged.mocks {
      merged.mocks = Some(mocks.resolved_against(merged.run.config_dir.as_deref()));
    }

    merged.apply_command_line();
    merged.browser.apply_use_engine();
    merged.browser.normalize();
    merged.apply_use_options();
    if merged.base_url.is_none()
      && let [server] = own.web_server.as_slice()
      && server.url.is_none()
      && server.port != 0
    {
      merged.base_url = Some(format!("http://localhost:{}", server.port));
    }
    Ok(merged)
  }
}

/// Overlay a project's `[projects.browser]` block onto the suite's browser
/// config, preserving parent `headless` when the project omitted it.
fn merge_project_browser(base: &mut BrowserConfig, pb: &BrowserConfig) {
  if pb.browser != "auto" || pb.backend != "auto" {
    base.browser.clone_from(&pb.browser);
    base.backend.clone_from(&pb.backend);
    base.transport = pb.transport;
    base.engine_defaulted = false;
    // Explicit project `browser`/`backend` supersedes an inherited root
    // `use.browserName` unless the project's own `use` overrides it below.
    base.use_options.browser_name = None;
  } else if pb.transport.is_some() {
    base.transport = pb.transport;
  }
  if let Some(ref ch) = pb.channel {
    base.channel = Some(ch.clone());
    base.use_options.channel = None;
    if let Some(launch) = &mut base.use_options.launch_options {
      launch.channel = None;
    }
  }
  if let Some(headless) = pb.headless_override {
    base.headless = headless;
    base.headless_override = Some(headless);
    base.use_options.headless = None;
  } else if !pb.headless {
    // Programmatic Rust construction that flipped `headless` to `false`
    // directly without going through serde.
    base.headless = false;
    base.headless_override = Some(false);
    base.use_options.headless = None;
  }
  if let Some(ref ep) = pb.executable_path {
    base.executable_path = Some(ep.clone());
    if let Some(launch) = &mut base.use_options.launch_options {
      launch.executable_path = None;
    }
  }
  if !pb.args.is_empty() {
    base.args.clone_from(&pb.args);
  }
  if let Some(ref vp) = pb.viewport {
    base.viewport = Some(vp.clone());
    base.viewport_maximized = pb.viewport_maximized;
  }
  if let Some(slow_mo) = pb.slow_mo {
    base.slow_mo = Some(slow_mo);
    if let Some(launch) = &mut base.use_options.launch_options {
      launch.slow_mo = None;
    }
  }
  // A project's preferences add to the suite's, and win per name.
  base.firefox_user_prefs.extend(
    pb.firefox_user_prefs
      .iter()
      .map(|(name, value)| (name.clone(), value.clone())),
  );
  merge_context(&mut base.use_options, &pb.use_options);
}

/// The `use` keys a device descriptor pre-seeds, plus the runner
/// options Playwright spells in `use`. Split out of [`merge_context`]
/// only for length; every one follows the same rule — the overlay wins
/// where it speaks.
fn merge_device_and_runner_keys(base: &mut ContextConfig, overlay: &ContextConfig) {
  if overlay.device.is_some() {
    base.device.clone_from(&overlay.device);
  }
  if overlay.viewport.is_some() {
    base.viewport.clone_from(&overlay.viewport);
    base.viewport_maximized = overlay.viewport_maximized;
  }
  if overlay.screen.is_some() {
    base.screen.clone_from(&overlay.screen);
  }
  if overlay.browser_name.is_some() {
    base.browser_name.clone_from(&overlay.browser_name);
  }
  if overlay.headless.is_some() {
    base.headless = overlay.headless;
  }
  if overlay.channel.is_some() {
    base.channel.clone_from(&overlay.channel);
  }
  if overlay.launch_options.is_some() {
    base.launch_options.clone_from(&overlay.launch_options);
  }
  if overlay.connect_options.is_some() {
    base.connect_options.clone_from(&overlay.connect_options);
  }
  if overlay.default_browser_type.is_some() {
    base.default_browser_type.clone_from(&overlay.default_browser_type);
  }
  if overlay.base_url.is_some() {
    base.base_url.clone_from(&overlay.base_url);
  }
  if overlay.action_timeout.is_some() {
    base.action_timeout = overlay.action_timeout;
  }
  if overlay.navigation_timeout.is_some() {
    base.navigation_timeout = overlay.navigation_timeout;
  }
  if overlay.trace.is_some() {
    base.trace.clone_from(&overlay.trace);
  }
  if overlay.video.is_some() {
    base.video.clone_from(&overlay.video);
  }
  if overlay.screenshot.is_some() {
    base.screenshot.clone_from(&overlay.screenshot);
  }
}

/// Put `overlay` over `base`, key by key: what it does not name stays.
fn merge_context(base: &mut ContextConfig, overlay: &ContextConfig) {
  merge_device_and_runner_keys(base, overlay);
  base.is_mobile = overlay.is_mobile.or(base.is_mobile);
  base.has_touch = overlay.has_touch.or(base.has_touch);
  if overlay.color_scheme.is_some() {
    base.color_scheme.clone_from(&overlay.color_scheme);
  }
  if overlay.locale.is_some() {
    base.locale.clone_from(&overlay.locale);
  }
  if overlay.device_scale_factor.is_some() {
    base.device_scale_factor = overlay.device_scale_factor;
  }
  base.offline = overlay.offline.or(base.offline);
  base.java_script_enabled = overlay.java_script_enabled.or(base.java_script_enabled);
  base.bypass_csp = overlay.bypass_csp.or(base.bypass_csp);
  base.locate_only_visible = overlay.locate_only_visible.or(base.locate_only_visible);
  base.accept_downloads = overlay.accept_downloads.or(base.accept_downloads);
  if overlay.user_agent.is_some() {
    base.user_agent.clone_from(&overlay.user_agent);
  }
  if overlay.timezone_id.is_some() {
    base.timezone_id.clone_from(&overlay.timezone_id);
  }
  if overlay.geolocation.is_some() {
    base.geolocation.clone_from(&overlay.geolocation);
  }
  if overlay.network_conditions.is_some() {
    base.network_conditions = overlay.network_conditions;
  }
  if overlay.cpu_throttling.is_some() {
    base.cpu_throttling = overlay.cpu_throttling;
  }
  if !overlay.permissions.is_empty() {
    base.permissions.clone_from(&overlay.permissions);
  }
  if !overlay.extra_http_headers.is_empty() {
    base.extra_http_headers.clone_from(&overlay.extra_http_headers);
  }
  if !overlay.http_credentials.is_empty() {
    base.http_credentials.clone_from(&overlay.http_credentials);
  }
  base.ignore_https_errors = overlay.ignore_https_errors.or(base.ignore_https_errors);
  if !overlay.ca_certs.is_empty() {
    base.ca_certs.clone_from(&overlay.ca_certs);
  }
  if !overlay.client_certificates.is_empty() {
    base.client_certificates.clone_from(&overlay.client_certificates);
  }
  if overlay.proxy.is_some() {
    base.proxy.clone_from(&overlay.proxy);
  }
  if overlay.service_workers.is_some() {
    base.service_workers.clone_from(&overlay.service_workers);
  }
  if overlay.storage_state.is_some() {
    base.storage_state.clone_from(&overlay.storage_state);
  }
  if overlay.reduced_motion.is_some() {
    base.reduced_motion.clone_from(&overlay.reduced_motion);
  }
  if overlay.forced_colors.is_some() {
    base.forced_colors.clone_from(&overlay.forced_colors);
  }
  if overlay.contrast.is_some() {
    base.contrast.clone_from(&overlay.contrast);
  }
  if overlay.strict_selectors.is_some() {
    base.strict_selectors = overlay.strict_selectors;
  }
  if !overlay.context_options.is_empty() {
    base.context_options.clone_from(&overlay.context_options);
  }
  if overlay.test_id_attribute.is_some() {
    base.test_id_attribute.clone_from(&overlay.test_id_attribute);
  }
  // Open keys overlay one at a time: a project setting `use.profile`
  // must not drop the config's `use.theme`.
  for (key, value) in &overlay.extra {
    base.extra.insert(key.clone(), value.clone());
  }
}
