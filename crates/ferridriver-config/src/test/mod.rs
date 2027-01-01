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
mod kinds;
mod media;
mod project;
mod read;
#[cfg(test)]
mod tests;

pub use crate::browser::{ViewportConfig, ViewportOverride};
use browser_opts::one_or_many_servers;
pub use browser_opts::*;
pub use expect::*;
pub use ferrijs_test_runner::config::{
  CaptureGitInfo, CliOverrides as RunOverrides, DEFAULT_EXPECT_TIMEOUT_MS, ExpectConfig as RunExpect, FilePattern,
  ProjectConfig as RunProject, RegExpPattern, ReportSlowTestsConfig, ReporterConfig, Retries, RetryRule, RetryStrategy,
  ShardArg, StringOrList, TestConfig as RunConfig, TestLocation, ToPassConfig, UpdateSnapshotsMode, default_workers,
  parse_workers,
};
pub use kinds::*;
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
  /// Files to run also where no `testMatch` names them.
  pub files: Vec<PathBuf>,
  /// What of the test files to run, where something is named: paths, globs or expressions.
  pub patterns: Vec<String>,
  pub trace: Option<TraceMode>,
  pub video: Option<VideoMode>,
  /// Whether somebody looks at the traces while tests run: every test has one, written as it is
  /// recorded.
  pub follows_traces: bool,
  /// The `use` options that have a flag.
  pub use_options: ContextConfig,
  /// `launchOptions.executablePath`, while the others stay.
  pub executable_path: Option<String>,
  /// `launchOptions.args`, while the others stay.
  pub browser_args: Vec<String>,
}

/// The `[test]` table.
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
  /// What `use` comes to, with the instances of `[browser]`.
  #[serde(skip)]
  pub browser: BrowserConfig,
  /// `use.baseURL`, or that of a server the run starts.
  #[serde(skip)]
  pub base_url: Option<String>,
  /// What the command line asks for, over this config and its projects.
  #[serde(skip)]
  pub command_line: Box<CommandLine>,
  /// `use.screenshot`, `use.video` and `use.trace` as they come out, so every consumer asks one
  /// place.
  #[serde(skip)]
  pub screenshot: ScreenshotOption,
  #[serde(skip)]
  pub video: VideoConfig,
  #[serde(skip)]
  pub trace: TraceMode,
  #[serde(default, deserialize_with = "one_or_many_servers")]
  pub web_server: Vec<WebServerConfig>,
  #[serde(default)]
  pub update_source_method: UpdateSourceMethod,
  #[serde(default)]
  pub build: BuildConfig,
  /// How feature files run.
  pub bdd: BddConfig,
  /// The tests that Cargo builds, if they are part of every run.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub rust: Option<RustConfig>,
  /// Run tests in a random order. A number or a name is the seed of one.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub shuffle: Option<Shuffle>,
  /// Parts of a config by the name that `--profile` picks them with.
  pub profiles: BTreeMap<String, serde_json::Value>,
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
  /// Serve `msw` and `@msw/playwright` from `ferrimock`, which is in the binary,
  /// instead of the packages. Read before a module can be, so it goes in a
  /// document.
  #[serde(default)]
  pub native_msw: bool,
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
      browser: BrowserConfig::default(),
      base_url: None,
      command_line: Box::default(),
      screenshot: ScreenshotOption {
        mode: ScreenshotMode::OnlyOnFailure,
        ..ScreenshotOption::default()
      },
      video: VideoConfig::default(),
      trace: TraceMode::Off,
      web_server: Vec::new(),
      update_source_method: UpdateSourceMethod::default(),
      build: BuildConfig::default(),
      bdd: BddConfig::default(),
      rust: None,
      shuffle: None,
      profiles: BTreeMap::new(),
      context_prewarm: None,
      stable_check: StableCheck::default(),
      context_reuse: false,
      native_msw: false,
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
    let is_quicker_for_it = |name| {
      [ferridriver::products::CHROMIUM, ferridriver::products::WEBKIT]
        .iter()
        .any(|known| known.name() == name)
    };
    let suits = match self.browser.browser.as_str() {
      // Chromium, unless the protocol is one of another browser's.
      "auto" => !matches!(self.browser.backend.as_str(), "juggler" | "bidi" | "webdriver"),
      name => is_quicker_for_it(name),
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
      let used = ProjectPart::read(project)
        .ok()
        .and_then(|(project, _)| project.use_options);
      keys.extend(used.into_iter().flat_map(|used| used.extra.into_keys()));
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

  /// Put what `use` says into the fields that everyone asks.
  pub fn apply_use_options(&mut self) {
    self.browser.resolve();
    let used = self.browser.use_options.clone();
    if let Some(ref url) = used.base_url {
      self.base_url = Some(url.clone());
    }
    if let Some(ref trace) = used.trace {
      self.trace = trace.mode;
    }
    // Unless none are wanted in so many words.
    let line = &self.command_line;
    if line.follows_traces && line.trace.is_none() && self.trace == TraceMode::Off {
      self.trace = TraceMode::On;
    }
    if let Some(ref video) = used.video {
      self.video.mode = video.mode;
      if let Some(ref size) = video.size {
        self.video.width = Some(u32::try_from(size.width.max(0)).unwrap_or(u32::MAX));
        self.video.height = Some(u32::try_from(size.height.max(0)).unwrap_or(u32::MAX));
      }
    }
    if let Some(ref screenshot) = used.screenshot {
      self.screenshot = screenshot.clone();
    }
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
    if line.executable_path.is_some() {
      used.launch_options.get_or_insert_default().executable_path = line.executable_path;
    }
    if !line.browser_args.is_empty() {
      used.launch_options.get_or_insert_default().args = line.browser_args;
    }
    // A mode alone: what else the config says about recording stays.
    if let Some(mode) = line.trace {
      used.trace.get_or_insert_default().mode = mode;
    }
    if let Some(mode) = line.video {
      used.video.get_or_insert_default().mode = mode;
    }
  }

  /// Run without a window, or in one, whatever the config and its projects say.
  pub fn run_headless(&mut self, headless: bool) {
    self.command_line.use_options.headless = Some(headless);
    self.browser.use_options.headless = Some(headless);
    self.browser.resolve();
  }

  /// How often each test runs, unless its project is only depended on.
  #[must_use]
  pub fn repetitions(&self) -> u32 {
    self.command_line.repeat_each.unwrap_or(self.run.repeat_each)
  }

  /// What one BDD step may take, in ms.
  #[must_use]
  pub fn step_timeout(&self) -> u64 {
    self.bdd.step_timeout.unwrap_or(self.run.timeout)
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
    if let Some(matchers) = own.matchers {
      merged.matchers = matchers;
    }
    if let Some(bdd) = &own.bdd {
      merged.bdd = own_bdd(&self.bdd, bdd)?;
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

/// `base` with a project's own `bdd` table over it.
fn own_bdd(base: &BddConfig, own: &serde_json::Map<String, serde_json::Value>) -> Result<BddConfig, ReadError> {
  base.with(own).map_err(|error| {
    ReadError {
      path: String::new(),
      message: error.to_string(),
    }
    .within("bdd")
  })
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
    let is_other = match &base.browser_name {
      Some(name) => overlay.browser_name.as_ref() != Some(name),
      None => overlay
        .browser_name
        .as_ref()
        .is_some_and(|name| !browser_opts::fits(name, base.backend.as_deref(), base.transport)),
    };
    if is_other {
      // They say how the former browser is driven.
      base.backend = None;
      base.transport = None;
      base.channel = None;
    }
    base.browser_name.clone_from(&overlay.browser_name);
  }
  if overlay.backend.is_some() {
    base.backend.clone_from(&overlay.backend);
  }
  base.transport = overlay.transport.or(base.transport);
  if overlay.instance.is_some() {
    base.instance.clone_from(&overlay.instance);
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
  if overlay.context_options.is_some() {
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
