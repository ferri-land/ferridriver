//! HTML reporter: one self-contained report file for a whole run.
//!
//! Collects every attempt of every test, serializes to JSON, and embeds it in
//! a page that is built from `ui/`, as UI mode's is. There is nothing to
//! serve: the file opens from disk.
//!
//! Artifacts travel with the report: images and anything else that is small
//! enough become `data:` URLs, and larger ones, such as videos and traces, are
//! kept in a directory beside it.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use rustc_hash::{FxHashMap, FxHashSet};

use crate::model::{
  Attachment, AttachmentBody, StepStatus, TestAnnotation, TestFailure, TestId, TestOutcome, TestStep,
};
use crate::reporter::api::Case;
use crate::reporter::base::{
  Out, ResultCollector, TestRecord, attempt_errors, expected_status_str, parse_error_location,
};
use crate::reporter::store::Store;
use crate::reporter::tree::ReportTree;
use crate::reporter::{Reporter, ReporterEvent};

/// Biggest artifact that still travels inside the report. Past this a
/// self-contained file stops being openable, so the report links instead.
const INLINE_LIMIT: u64 = 2 * 1024 * 1024;

/// What the page is made of. It is the model that UI mode has of its tests, `ui/src/model.ts`,
/// so that both show them by the same components.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HtmlReport {
  #[serde(skip_serializing_if = "Option::is_none")]
  title: Option<String>,
  tests: Vec<HtmlTest>,
  /// Every project that produced a test, in first-seen order — the report
  /// of a multi-project run has to say which one a result came from.
  projects: Vec<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  loads: Option<crate::loads::Loads>,
  /// Failures that belonged to no test (config, global setup, a worker
  /// that died). Without them a report can show zero failures for a run
  /// that never got off the ground.
  errors: Vec<HtmlError>,
  duration: u64,
  start_time: u64,
  #[serde(skip_serializing_if = "serde_json::Value::is_null")]
  metadata: serde_json::Value,
  /// Groups are describes, listed by name, rather than files in run
  /// order (Playwright's `mergeFiles`).
  merge_files: bool,
  /// Suppress the "Copy as prompt" button on failing tests (Playwright's `noCopyPrompt`).
  no_copy_prompt: bool,
}

#[derive(serde::Serialize)]
struct HtmlTest {
  /// Stable identity — the name a trace file carries on disk, and what
  /// a UI asks to re-run by.
  id: String,
  project: String,
  title: String,
  /// The describes around it, outermost first.
  path: Vec<String>,
  file: String,
  line: usize,
  tags: Vec<String>,
  annotations: Vec<HtmlAnnotation>,
  expected: &'static str,
  /// Its attempts, oldest first, with those of all its repetitions.
  results: Vec<HtmlResult>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HtmlResult {
  id: String,
  retry: u32,
  repeat: u32,
  worker: u32,
  start_time: u64,
  duration: u64,
  status: &'static str,
  /// Soft assertions included.
  errors: Vec<HtmlError>,
  attachments: Vec<HtmlAttachment>,
  annotations: Vec<HtmlAnnotation>,
  /// Their images are looked up among `attachments` by name.
  snapshots: Vec<crate::snapshot_record::SnapshotComparison>,
  steps: Vec<HtmlStep>,
  output: Vec<HtmlOutput>,
}

#[derive(serde::Serialize)]
struct HtmlOutput {
  stream: &'static str,
  text: String,
}

#[derive(serde::Serialize)]
struct HtmlLocation {
  file: String,
  line: usize,
  column: usize,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HtmlError {
  message: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  stack: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  snippet: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  diff: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  location: Option<HtmlLocation>,
  /// Page accessibility snapshot captured at the point of failure.
  #[serde(skip_serializing_if = "Option::is_none")]
  error_context: Option<String>,
}

#[derive(serde::Serialize)]
struct HtmlAnnotation {
  #[serde(rename = "type")]
  kind: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  description: Option<String>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HtmlAttachment {
  name: String,
  content_type: String,
  /// Where it was, for one that could not be kept.
  #[serde(skip_serializing_if = "Option::is_none")]
  path: Option<String>,
  /// Where the report keeps it: a `data:` URL for one small enough to be in the report itself.
  #[serde(skip_serializing_if = "Option::is_none")]
  url: Option<String>,
  /// What it says, if it is a small text.
  #[serde(skip_serializing_if = "Option::is_none")]
  text: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  size: Option<u64>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HtmlStep {
  id: String,
  title: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  subtitle: Option<String>,
  category: String,
  start_time: u64,
  duration: u64,
  #[serde(skip_serializing_if = "Option::is_none")]
  error: Option<String>,
  #[serde(skip_serializing_if = "std::ops::Not::not")]
  skipped: bool,
  /// The step's own file — a `.feature` line for BDD, the `test.step`
  /// call site (or its `{ location }`) otherwise.
  #[serde(skip_serializing_if = "Option::is_none")]
  location: Option<HtmlLocation>,
  /// The lines around it.
  #[serde(skip_serializing_if = "Option::is_none")]
  snippet: Option<String>,
  /// True when this step or any nested descendant step owns an attachment.
  #[serde(skip_serializing_if = "std::ops::Not::not")]
  has_attachments: bool,
  steps: Vec<HtmlStep>,
}

fn millis(duration: Duration) -> u64 {
  u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn epoch_millis(time: SystemTime) -> u64 {
  time.duration_since(SystemTime::UNIX_EPOCH).map_or(0, millis)
}

/// When `finalize` opens the finished report in a browser. Mirrors
/// Playwright's `open` option on the HTML reporter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpenMode {
  Always,
  #[default]
  Never,
  OnFailure,
}

impl OpenMode {
  #[must_use]
  pub fn parse(value: &str) -> Self {
    match value {
      "always" => Self::Always,
      "on-failure" | "on_failure" => Self::OnFailure,
      _ => Self::Never,
    }
  }
}

/// The lines of source around each step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Snippets {
  Shown,
  Omitted,
}

pub struct HtmlReporter {
  output_path: PathBuf,
  collector: ResultCollector,
  /// `None` when nobody is there to see it.
  open: Option<OpenMode>,
  merge_files: bool,
  only_failures: bool,
  no_copy_prompt: bool,
  title: Option<String>,
  snippets: Snippets,
  attachments_base: Option<String>,
}

impl HtmlReporter {
  #[must_use]
  pub fn new(output_path: PathBuf) -> Self {
    Self {
      output_path,
      collector: ResultCollector::new(),
      open: None,
      merge_files: false,
      only_failures: false,
      no_copy_prompt: false,
      title: None,
      snippets: Snippets::Shown,
      attachments_base: None,
    }
  }

  /// What the report is called (Playwright's `title`).
  #[must_use]
  pub fn with_title(mut self, title: Option<String>) -> Self {
    self.title = title;
    self
  }

  /// Leave out the source around each step (Playwright's `noSnippets`).
  #[must_use]
  pub fn with_no_snippets(mut self, no_snippets: bool) -> Self {
    self.snippets = if no_snippets {
      Snippets::Omitted
    } else {
      Snippets::Shown
    };
    self
  }

  /// Where the attachments beside the report will be, if they are uploaded
  /// somewhere else (Playwright's `attachmentsBaseURL`).
  #[must_use]
  pub fn with_attachments_base(mut self, base: Option<String>) -> Self {
    self.attachments_base = base;
    self
  }

  /// Include only unexpected, flaky, and interrupted tests in the report
  /// (Playwright's `onlyFailures`).
  #[must_use]
  pub fn with_only_failures(mut self, only_failures: bool) -> Self {
    self.only_failures = only_failures;
    self
  }

  /// Playwright's `mergeFiles`: group tests by their outermost
  /// `describe` instead of the file they are in, so one suite split
  /// over several files reads as one.
  #[must_use]
  pub fn with_merge_files(mut self, merge_files: bool) -> Self {
    self.merge_files = merge_files;
    self
  }

  /// Omit the "Copy AI prompt" action on failing and flaky tests
  /// (Playwright's `noCopyPrompt`).
  #[must_use]
  pub fn with_no_copy_prompt(mut self, no_copy_prompt: bool) -> Self {
    self.no_copy_prompt = no_copy_prompt;
    self
  }

  /// When the finished report opens in a browser, for someone who is there to
  /// see it. Without this it never does: a CI job must not try to launch one.
  #[must_use]
  pub fn with_open_mode(mut self, open: OpenMode) -> Self {
    self.open = Some(open);
    self
  }

  fn report(&self) -> HtmlReport {
    let mut kit = Kit {
      store: Store::beside(&self.output_path, self.attachments_base.clone()),
      sources: (self.snippets == Snippets::Shown).then(Sources::default),
    };
    let mut tests: Vec<HtmlTest> = Vec::new();
    // Its repetitions are results of the test that is repeated.
    let mut listed: FxHashMap<String, usize> = FxHashMap::default();
    for record in self.collector.records() {
      if self.only_failures && !record.is_failure_or_flaky() {
        continue;
      }
      let id = listed_id(record);
      let at = *listed.entry(id.clone()).or_insert_with(|| {
        tests.push(html_test(record, id));
        tests.len() - 1
      });
      let results = record.attempts.iter().map(|attempt| result_of(attempt, &mut kit));
      tests[at].results.extend(results);
    }
    let tree = ReportTree::of(&self.collector);
    let cases = tree.root.all_cases();
    if !self.only_failures {
      let held = cases.iter().filter(|case| tree.record(case).is_none());
      tests.extend(held.map(|case| unstarted(case)));
    }
    // As they are written, and not as they came to an end.
    let places: FxHashMap<&str, usize> = cases
      .iter()
      .enumerate()
      .map(|(at, case)| (case.id.as_str(), at))
      .collect();
    tests.sort_by_key(|test| places.get(test.id.as_str()).copied().unwrap_or(usize::MAX));
    kit.store.sweep();
    HtmlReport {
      title: self.title.clone(),
      projects: self
        .collector
        .projects()
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect(),
      loads: crate::loads::last(),
      errors: self
        .collector
        .errors
        .iter()
        .map(|e| html_error(e, &TestId::default()))
        .collect(),
      tests,
      duration: millis(self.collector.run.duration),
      start_time: epoch_millis(self.collector.run.start_time),
      metadata: self.collector.run.metadata.clone(),
      merge_files: self.merge_files,
      no_copy_prompt: self.no_copy_prompt,
    }
  }

  /// Hand the finished file to the platform's opener. Best effort: a
  /// headless CI box has no opener and must not fail the run for it.
  fn open_in_browser(&self) {
    let opener = if cfg!(target_os = "macos") {
      "open"
    } else if cfg!(target_os = "windows") {
      "explorer"
    } else {
      "xdg-open"
    };
    match std::process::Command::new(opener).arg(&self.output_path).spawn() {
      Ok(_) => {},
      Err(e) => tracing::warn!("could not open the HTML report: {e}"),
    }
  }
}

#[async_trait::async_trait]
impl Reporter for HtmlReporter {
  async fn on_event(&mut self, event: &ReporterEvent) {
    self.collector.observe(event);
  }

  async fn finalize(&mut self) -> Result<(), crate::reporter::ReportError> {
    let report = self.report();
    let failed = self.collector.counts().unexpected > 0 || !report.errors.is_empty();

    let json = serde_json::to_string(&report)?;
    // The payload rides in a `application/json` block, so the only thing
    // that could end it early is a literal `</script>` inside a test name
    // or a captured console line.
    let json = json.replace("</", "<\\/");
    let html = HTML_TEMPLATE.replace("/*REPORT_DATA*/", &json);

    if let Some(parent) = self.output_path.parent() {
      std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&self.output_path, html)?;

    tracing::info!("HTML report: {}", self.output_path.display());
    match self.open {
      None => {},
      Some(OpenMode::Always) => self.open_in_browser(),
      Some(OpenMode::OnFailure) if failed => self.open_in_browser(),
      Some(OpenMode::OnFailure | OpenMode::Never) => {
        let path = self.output_path.display();
        Out::default().write(&format!(
          "\n  To open the HTML report run:\n\n    ferridriver report show {path}\n"
        ));
      },
    }
    Ok(())
  }
}

/// What a report is made with beside the results.
struct Kit {
  store: Store,
  sources: Option<Sources>,
}

/// The files steps are in, read once each.
#[derive(Default)]
struct Sources(FxHashMap<String, Vec<String>>);

impl Sources {
  /// The line a step is at with the one before and after it, numbered.
  fn around(&mut self, at: &crate::model::StepLocation) -> Option<String> {
    let lines = self.0.entry(at.file.clone()).or_insert_with(|| {
      let source = std::fs::read_to_string(&at.file).unwrap_or_default();
      source.lines().map(str::to_string).collect()
    });
    let line = usize::try_from(at.line)
      .ok()
      .filter(|line| (1..=lines.len()).contains(line))?;
    let shown = line.saturating_sub(1).max(1)..=(line + 1).min(lines.len());
    let wide = shown.end().to_string().len();
    let numbered = shown.map(|number| {
      let mark = if number == line { '>' } else { ' ' };
      format!("{mark} {number:>wide$} | {}", lines[number - 1])
    });
    Some(numbered.collect::<Vec<_>>().join("\n"))
  }
}

/// The describes of a title that the file leads and the test's own title ends.
fn describes(titles: &[String]) -> Vec<String> {
  let inner = titles.get(1..titles.len().saturating_sub(1));
  inner.unwrap_or_default().to_vec()
}

/// A test the run never got to.
fn unstarted(case: &Case) -> HtmlTest {
  // Before the file come the root and the project.
  let titles = case.title_path.get(2..).unwrap_or_default();
  HtmlTest {
    id: case.id.clone(),
    project: case.project_name.clone(),
    title: case.title.clone(),
    path: describes(titles),
    file: titles.first().cloned().unwrap_or_default(),
    line: case.location.line,
    tags: case.tags.clone(),
    annotations: Vec::new(),
    expected: "passed",
    results: Vec::new(),
  }
}

/// The id of the test as it is listed, which its repetitions share.
fn listed_id(record: &TestRecord) -> String {
  let id = TestId {
    repeat_each_index: 0,
    ..record.id().clone()
  };
  id.stable_id(&record.key.project)
}

fn html_test(record: &TestRecord, listed_as: String) -> HtmlTest {
  let last = record.last();
  let id = record.id();
  HtmlTest {
    id: listed_as,
    project: record.key.project.clone(),
    title: id.name.clone(),
    path: describes(&id.title_path()),
    file: id.file.clone(),
    line: id.line.unwrap_or_default(),
    tags: tags_of(&last.annotations),
    annotations: annotations_of(&last.annotations),
    expected: expected_status_str(last.expected_status),
    results: Vec::new(),
  }
}

fn html_error(failure: &TestFailure, test_id: &TestId) -> HtmlError {
  let thrown = failure.stack.as_deref().and_then(parse_error_location);
  let location = thrown.map(|at| HtmlLocation {
    file: at.file,
    line: at.line,
    column: at.column,
  });
  let declared = || {
    Some(HtmlLocation {
      file: test_id.file.clone(),
      line: test_id.line?,
      column: 0,
    })
  };
  HtmlError {
    message: failure.message.clone(),
    stack: failure.stack.clone(),
    snippet: failure.snippet.clone(),
    diff: failure.diff.clone(),
    location: location.or_else(declared),
    error_context: failure.error_context.clone(),
  }
}

fn result_of(outcome: &TestOutcome, kit: &mut Kit) -> HtmlResult {
  let attached_step_ids: FxHashSet<&str> = outcome
    .attachments
    .iter()
    .filter_map(|attachment| attachment.step_id.as_deref())
    .collect();
  let (steps, _) = serialize_html_steps(&outcome.steps, &attached_step_ids, kit.sources.as_mut());
  let repeat = outcome.test_id.repeat_each_index;
  let output = [("stdout", &outcome.stdout), ("stderr", &outcome.stderr)];
  HtmlResult {
    id: format!("{repeat}-{}", outcome.attempt),
    retry: outcome.attempt.saturating_sub(1),
    repeat,
    worker: outcome.worker_index,
    start_time: epoch_millis(outcome.start_time),
    duration: millis(outcome.duration),
    status: super::status_name(outcome.status),
    errors: attempt_errors(outcome)
      .into_iter()
      .map(|e| html_error(e, &outcome.test_id))
      .collect(),
    attachments: attachments_of(outcome, &mut kit.store),
    // The test has them.
    annotations: Vec::new(),
    snapshots: outcome.snapshots.clone(),
    steps,
    output: output
      .into_iter()
      .filter(|(_, text)| !text.is_empty())
      .map(|(stream, text)| HtmlOutput {
        stream,
        text: text.clone(),
      })
      .collect(),
  }
}

fn tags_of(annotations: &[TestAnnotation]) -> Vec<String> {
  annotations
    .iter()
    .filter_map(|annotation| match annotation {
      TestAnnotation::Tag(tag) => Some(if tag.starts_with('@') {
        tag.clone()
      } else {
        format!("@{tag}")
      }),
      _ => None,
    })
    .collect()
}

fn annotations_of(annotations: &[TestAnnotation]) -> Vec<HtmlAnnotation> {
  annotations
    .iter()
    .filter_map(|annotation| {
      let (kind, description) = match annotation {
        TestAnnotation::Skip { reason, .. } => ("skip", reason.clone()),
        TestAnnotation::Fixme { reason, .. } => ("fixme", reason.clone()),
        TestAnnotation::Fail { reason, .. } => ("fail", reason.clone()),
        TestAnnotation::Slow { reason, .. } => ("slow", reason.clone()),
        TestAnnotation::Info { type_name, description } => {
          return Some(HtmlAnnotation {
            kind: type_name.clone(),
            description: Some(description.clone()),
          });
        },
        TestAnnotation::Tag(_) | TestAnnotation::Only | TestAnnotation::Lock(_) => return None,
      };
      Some(HtmlAnnotation {
        kind: kind.to_string(),
        description,
      })
    })
    .collect()
}

/// The attempt's artifacts, plus the failure screenshot the runner captures
/// outside the attachment list.
fn attachments_of(outcome: &TestOutcome, store: &mut Store) -> Vec<HtmlAttachment> {
  let attachments = outcome.attachments.iter();
  let mut out: Vec<HtmlAttachment> = attachments.map(|a| html_attachment(a, store)).collect();
  // The runner attaches its own failure screenshot; only synthesize one
  // when it did not, or the report shows the same picture twice.
  if let Some(screenshot) = outcome.error.as_ref().and_then(|failure| failure.screenshot.as_ref())
    && !out
      .iter()
      .any(|attachment| attachment.content_type.starts_with("image/"))
  {
    out.push(HtmlAttachment {
      name: "screenshot".to_string(),
      content_type: "image/png".to_string(),
      path: None,
      url: data_url("image/png", screenshot),
      text: None,
      size: Some(screenshot.len() as u64),
    });
  }
  out
}

fn html_attachment(attachment: &Attachment, store: &mut Store) -> HtmlAttachment {
  let (size, data_url, path) = match &attachment.body {
    AttachmentBody::Bytes(bytes) => (
      Some(bytes.len() as u64),
      data_url(&attachment.content_type, bytes),
      None,
    ),
    AttachmentBody::Path(path) => {
      let size = std::fs::metadata(path).ok().map(|meta| meta.len());
      // Of files only images are worth it: a video or a trace would bloat the
      // page past what a browser opens comfortably.
      let small = attachment.content_type.starts_with("image/") && size.is_some_and(|size| size <= INLINE_LIMIT);
      let bytes = small.then(|| std::fs::read(path).ok()).flatten();
      let data_url = bytes.and_then(|bytes| data_url(&attachment.content_type, &bytes));
      (size, data_url, Some(path))
    },
  };
  let url = data_url.or_else(|| store.keep(attachment));
  HtmlAttachment {
    name: attachment.name.clone(),
    content_type: attachment.content_type.clone(),
    path: path.filter(|_| url.is_none()).map(|path| path.display().to_string()),
    url,
    text: text_of(attachment),
    size,
  }
}

fn text_of(attachment: &Attachment) -> Option<String> {
  let AttachmentBody::Bytes(bytes) = &attachment.body else {
    return None;
  };
  let is_text = attachment.content_type.starts_with("text/") || attachment.content_type == "application/json";
  let is_small = bytes.len() as u64 <= INLINE_LIMIT;
  (is_text && is_small).then(|| String::from_utf8_lossy(bytes).into_owned())
}

fn data_url(content_type: &str, bytes: &[u8]) -> Option<String> {
  use base64::Engine as _;
  if bytes.len() as u64 > INLINE_LIMIT {
    return None;
  }
  let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
  Some(format!("data:{content_type};base64,{encoded}"))
}

fn serialize_html_steps(
  steps: &[TestStep],
  attached_step_ids: &FxHashSet<&str>,
  mut sources: Option<&mut Sources>,
) -> (Vec<HtmlStep>, bool) {
  let mut out = Vec::new();
  let mut any_attached = false;
  for step in steps {
    let (children, children_attached) = serialize_html_steps(&step.steps, attached_step_ids, sources.as_deref_mut());
    let self_attached = attached_step_ids.contains(step.step_id.as_str());
    let has_attachments = self_attached || children_attached;
    if has_attachments {
      any_attached = true;
    }
    if step.category.is_visible() {
      out.push(HtmlStep {
        id: step.step_id.clone(),
        title: step.title.clone(),
        subtitle: step.subtitle.clone(),
        category: step.category.to_string(),
        start_time: epoch_millis(step.start_time),
        duration: millis(step.duration),
        error: step.error.clone(),
        skipped: step.status == StepStatus::Skipped,
        location: step.location.as_ref().map(|at| HtmlLocation {
          file: at.file.clone(),
          line: usize::try_from(at.line).unwrap_or_default(),
          column: usize::try_from(at.column).unwrap_or_default(),
        }),
        snippet: match (&step.location, &mut sources) {
          (Some(location), Some(sources)) => sources.around(location),
          _ => None,
        },
        has_attachments,
        steps: children,
      });
    }
  }
  (out, any_attached)
}

const HTML_TEMPLATE: &str = include_str!("../ui_assets/report.html");

#[cfg(test)]
mod tests {
  use std::path::Path;
  use std::sync::Arc;
  use std::time::Duration;

  use super::*;
  use crate::model::{StepCategory, StepStatus, TestFailure, TestId, TestStatus};
  use crate::reporter::ReporterEvent;

  fn outcome(name: &str, status: TestStatus, attempt: u32) -> TestOutcome {
    TestOutcome {
      test_id: TestId {
        root_path: None,
        repeat_each_index: 0,
        file: "specs/a.spec.ts".into(),
        suite: None,
        name: name.into(),
        line: Some(1),
        column: None,
      },
      status,
      duration: Duration::from_millis(120),
      attempt,
      max_attempts: 2,
      project_name: "webkit".into(),
      ..Default::default()
    }
  }

  fn step(id: &str, title: &str, category: StepCategory, children: Vec<TestStep>) -> TestStep {
    TestStep {
      step_id: id.into(),
      title: title.into(),
      category,
      duration: Duration::from_millis(25),
      status: StepStatus::Passed,
      error: None,
      location: None,
      start_time: std::time::SystemTime::UNIX_EPOCH,
      metadata: None,
      annotations: Vec::new(),
      subtitle: None,
      params: None,
      parent_step_id: None,
      steps: children,
    }
  }

  async fn record(reporter: &mut HtmlReporter, outcome: TestOutcome) {
    reporter
      .on_event(&ReporterEvent::TestFinished {
        outcome: Arc::new(outcome),
      })
      .await;
  }

  #[tokio::test]
  async fn a_retried_test_keeps_every_attempt_and_reads_as_flaky() {
    let mut reporter = HtmlReporter::new(PathBuf::from("report.html"));
    let mut first = outcome("logs in", TestStatus::Failed, 1);
    first.error = Some(TestFailure::msg("boom"));
    record(&mut reporter, first).await;
    record(&mut reporter, outcome("logs in", TestStatus::Passed, 2)).await;

    let report = reporter.report();
    assert_eq!(report.tests.len(), 1, "attempts fold into one test");
    let test = &report.tests[0];
    let results: Vec<_> = test
      .results
      .iter()
      .map(|result| (result.retry, result.status))
      .collect();
    assert_eq!(results, [(0, "failed"), (1, "passed")]);
    assert_eq!(test.expected, "passed");
    assert_eq!(test.project, "webkit");
  }

  #[tokio::test]
  async fn snapshot_comparisons_reach_the_report_with_their_images() {
    use crate::snapshot_record::{SnapshotComparison, SnapshotComparisonKind, SnapshotStatus};
    let mut reporter = HtmlReporter::new(PathBuf::from("report.html"));
    let mut failed = outcome("hero", TestStatus::Failed, 1);
    let mut comparison = SnapshotComparison::new(
      "hero.png".into(),
      SnapshotComparisonKind::Screenshot,
      "/base/hero.png".into(),
      SnapshotStatus::Changed,
    );
    comparison.actual = Some("hero-actual.png".into());
    comparison.diff_ratio = Some(0.125);
    failed.snapshots = vec![comparison];
    failed.attachments = vec![Attachment {
      name: "hero-actual.png".into(),
      content_type: "image/png".into(),
      body: AttachmentBody::Bytes(vec![137, 80, 78, 71]),
      step_id: None,
    }];
    record(&mut reporter, failed).await;
    let report = reporter.report();
    let json = serde_json::to_value(&report).unwrap();
    let attempt = &json["tests"][0]["results"][0];
    assert_eq!(attempt["snapshots"][0]["status"], "changed");
    assert_eq!(attempt["snapshots"][0]["actual"], "hero-actual.png");
    assert!(
      attempt["attachments"][0]["url"]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,")
    );
  }

  #[tokio::test]
  async fn tests_of_different_projects_stay_apart() {
    let mut reporter = HtmlReporter::new(PathBuf::from("report.html"));
    record(&mut reporter, outcome("logs in", TestStatus::Passed, 1)).await;
    let mut other = outcome("logs in", TestStatus::Passed, 1);
    other.project_name = "cdp-pipe".into();
    record(&mut reporter, other).await;
    let report = reporter.report();
    assert_eq!(report.tests.len(), 2, "same test, two projects, two rows");
    assert_eq!(report.projects, vec!["webkit", "cdp-pipe"]);
  }

  #[tokio::test]
  async fn a_test_has_the_describes_that_it_is_in() {
    let mut nested = outcome("pays", TestStatus::Passed, 1);
    nested.test_id.suite = Some("specs/a.spec.ts::Checkout::card".into());
    let mut reporter = HtmlReporter::new(PathBuf::from("report.html")).with_merge_files(true);
    record(&mut reporter, nested).await;
    record(&mut reporter, outcome("loose", TestStatus::Passed, 1)).await;
    let report = reporter.report();
    assert!(report.merge_files);
    assert_eq!(report.tests[0].path, ["Checkout", "card"]);
    assert_eq!(report.tests[1].path, [] as [String; 0]);
  }

  #[test]
  fn a_failure_screenshot_travels_with_the_report() {
    let mut failed = outcome("logs in", TestStatus::Failed, 1);
    failed.error = Some(TestFailure {
      screenshot: Some(vec![1, 2, 3]),
      ..TestFailure::msg("boom")
    });
    let attachments = attachments_of(&failed, &mut Store::beside(Path::new("report.html"), None));
    assert_eq!(attachments.len(), 1);
    assert!(
      attachments[0]
        .url
        .as_deref()
        .is_some_and(|url| url.starts_with("data:image/png;base64,")),
      "{:?}",
      attachments[0].url
    );
  }

  #[test]
  fn a_big_artifact_is_linked_rather_than_embedded() {
    let big = vec![0u8; usize::try_from(INLINE_LIMIT + 1).expect("fits in usize")];
    assert!(data_url("video/webm", &big).is_none(), "too big to travel inline");
    assert!(data_url("image/png", &[1, 2, 3]).is_some());
  }

  #[tokio::test]
  async fn a_run_error_reaches_the_report() {
    let mut reporter = HtmlReporter::new(PathBuf::from("report.html"));
    reporter
      .on_event(&ReporterEvent::RunError {
        error: Box::new(TestFailure {
          stack: Some("at setup.ts:3:1".into()),
          ..TestFailure::msg("global setup failed")
        }),
        worker_info: None,
      })
      .await;
    let report = reporter.report();
    assert_eq!(report.errors.len(), 1);
    let location = report.errors[0].location.as_ref().expect("where it was thrown");
    assert_eq!(
      (location.file.as_str(), location.line, location.column),
      ("setup.ts", 3, 1)
    );
  }

  #[tokio::test]
  async fn only_failures_filters_passing_and_skipped_tests() {
    let mut reporter = HtmlReporter::new(PathBuf::from("report.html")).with_only_failures(true);
    for o in [
      outcome("passes", TestStatus::Passed, 1),
      outcome("skipped", TestStatus::Skipped, 1),
      outcome("fails", TestStatus::Failed, 1),
      outcome("times out", TestStatus::TimedOut, 1),
      outcome("flaky", TestStatus::Failed, 1),
      outcome("flaky", TestStatus::Passed, 2),
      outcome("interrupted", TestStatus::Interrupted, 1),
    ] {
      record(&mut reporter, o).await;
    }
    let report = reporter.report();
    let names: Vec<&str> = report.tests.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(names, ["fails", "times out", "flaky", "interrupted"]);
  }

  #[tokio::test]
  async fn repeat_each_error_context_step_attachments_and_no_copy_prompt_serialize_cleanly() {
    let mut reporter = HtmlReporter::new(PathBuf::from("report.html")).with_no_copy_prompt(true);

    let mut plain = outcome("first run", TestStatus::Passed, 1);
    plain.steps = vec![step("s-plain", "click button", StepCategory::TestStep, Vec::new())];
    record(&mut reporter, plain).await;

    let mut repeated = outcome("repeated failure", TestStatus::Failed, 1);
    repeated.test_id.repeat_each_index = 2;
    repeated.error = Some(TestFailure {
      stack: Some("at specs/a.spec.ts:14:3".into()),
      diff: Some("- visible\n+ hidden".into()),
      error_context: Some("- main:\n  - button \"Submit\"".into()),
      ..TestFailure::msg("expected visible")
    });
    repeated.steps = vec![step(
      "s-parent",
      "checkout flow",
      StepCategory::TestStep,
      vec![step("s-child", "capture receipt", StepCategory::TestStep, Vec::new())],
    )];
    repeated.attachments = vec![Attachment {
      name: "receipt.txt".into(),
      content_type: "text/plain".into(),
      body: AttachmentBody::Bytes(b"ok".to_vec()),
      step_id: Some("s-child".into()),
    }];
    record(&mut reporter, repeated).await;

    let report = reporter.report();
    assert!(report.no_copy_prompt);
    let json = serde_json::to_value(&report).expect("json");
    assert_eq!(json["noCopyPrompt"], true);
    let plain = &json["tests"][0]["results"][0];
    assert_eq!(plain["repeat"], 0);
    assert!(plain["steps"][0].get("hasAttachments").is_none());

    let failed = &json["tests"][1]["results"][0];
    assert_eq!(failed["repeat"], 2);
    assert_eq!(failed["errors"][0]["errorContext"], "- main:\n  - button \"Submit\"");
    assert_eq!(failed["steps"][0]["hasAttachments"], true);
    assert_eq!(failed["steps"][0]["steps"][0]["hasAttachments"], true);
    assert_eq!(failed["attachments"][0]["text"], "ok");
  }

  #[tokio::test]
  async fn repetitions_are_results_of_one_test() {
    let mut reporter = HtmlReporter::new(PathBuf::from("report.html"));
    for repeat in 0..3 {
      let mut again = outcome("again", TestStatus::Passed, 1);
      again.test_id.repeat_each_index = repeat;
      record(&mut reporter, again).await;
    }
    let report = reporter.report();
    assert_eq!(report.tests.len(), 1);
    let repeats: Vec<u32> = report.tests[0].results.iter().map(|result| result.repeat).collect();
    assert_eq!(repeats, [0, 1, 2]);
  }

  #[tokio::test]
  async fn finalize_writes_valid_self_contained_html_and_propagates_hidden_step_attachments() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("report.html");
    let mut reporter = HtmlReporter::new(path.clone());

    let mut failed = outcome("handles </script> safely", TestStatus::Failed, 1);
    failed.worker_index = 2;
    failed.error = Some(TestFailure {
      stack: Some("at specs/a.spec.ts:10:5".into()),
      diff: Some("- expected\n+ actual".into()),
      error_context: Some("- button \"Save\"".into()),
      ..TestFailure::msg("assertion failed")
    });
    failed.steps = vec![step(
      "s-visible",
      "save form",
      StepCategory::TestStep,
      vec![step("s-fixture", "fixture capture", StepCategory::Fixture, Vec::new())],
    )];
    failed.attachments = vec![Attachment {
      name: "debug.txt".into(),
      content_type: "text/plain".into(),
      body: AttachmentBody::Bytes(b"payload".to_vec()),
      step_id: Some("s-fixture".into()),
    }];
    record(&mut reporter, failed).await;
    reporter.finalize().await.expect("finalize");

    let html = std::fs::read_to_string(&path).expect("read report");
    assert!(!html.contains("/*REPORT_DATA*/"));
    let marker = "<script id=\"report-data\" type=\"application/json\">";
    let start = html.find(marker).expect("data tag") + marker.len();
    let tail = html.get(start..).expect("tail");
    let end = tail.find("</script>").expect("closing tag");
    let parsed: serde_json::Value =
      serde_json::from_str(tail.get(..end).expect("json slice")).expect("valid embedded json");
    assert_eq!(parsed["tests"][0]["title"], "handles </script> safely");
    assert_eq!(parsed["tests"][0]["results"][0]["steps"][0]["hasAttachments"], true);
    assert_eq!(parsed["tests"][0]["results"][0]["worker"], 2);
  }
  #[tokio::test]
  async fn a_large_attachment_goes_with_the_report() {
    let dir = tempfile::tempdir().expect("a directory");
    let video = dir.path().join("video.webm");
    std::fs::write(&video, "moving pictures").expect("a file");
    let mut failed = outcome("plays", TestStatus::Failed, 1);
    failed.attachments = vec![Attachment {
      name: "video".into(),
      content_type: "video/webm".into(),
      body: AttachmentBody::Path(video),
      step_id: None,
    }];
    let path = dir.path().join("out/report.html");
    let mut reporter = HtmlReporter::new(path.clone());
    record(&mut reporter, failed).await;
    let report = serde_json::to_value(reporter.report()).expect("a report");
    let kept = &report["tests"][0]["results"][0]["attachments"][0];
    assert_eq!(kept.get("path"), None, "the machine it ran on is not named");
    let url = kept["url"].as_str().expect("where it is");
    let file = path.with_file_name(url);
    assert_eq!(std::fs::read(file).expect("the file"), b"moving pictures");
  }

  #[tokio::test]
  async fn a_step_comes_with_the_lines_around_it() {
    let dir = tempfile::tempdir().expect("a directory");
    let source = dir.path().join("a.spec.ts");
    std::fs::write(&source, "one\ntwo\nthree\nfour").expect("a file");
    let mut done = outcome("walks", TestStatus::Passed, 1);
    let mut at = step("s", "a step", StepCategory::TestStep, Vec::new());
    at.location = Some(crate::model::StepLocation::new(source.display().to_string(), 2));
    done.steps = vec![at];
    for (none, snippet) in [(false, Some("  1 | one\n> 2 | two\n  3 | three")), (true, None)] {
      let mut reporter = HtmlReporter::new(dir.path().join("report.html")).with_no_snippets(none);
      record(&mut reporter, done.clone()).await;
      let report = reporter.report();
      assert_eq!(report.tests[0].results[0].steps[0].snippet.as_deref(), snippet);
    }
  }

  #[tokio::test]
  async fn a_test_the_run_never_got_to_is_listed() {
    let mut planned = ResultCollector::new();
    for name in ["ran", "held"] {
      planned.observe(&ReporterEvent::TestFinished {
        outcome: Arc::new(outcome(name, TestStatus::Passed, 1)),
      });
    }
    let mut reporter = HtmlReporter::new(PathBuf::from("report.html")).with_title(Some("Nightly".into()));
    reporter
      .on_event(&ReporterEvent::RunStarted {
        total_tests: 2,
        num_workers: 1,
        metadata: serde_json::Value::Null,
        start_time: std::time::SystemTime::UNIX_EPOCH,
        preamble: Arc::new(crate::reporter::api::RunPreamble {
          suite: ReportTree::of(&planned).root,
          ..crate::reporter::api::RunPreamble::empty()
        }),
      })
      .await;
    record(&mut reporter, outcome("ran", TestStatus::Passed, 1)).await;
    let report = reporter.report();
    assert_eq!(report.title.as_deref(), Some("Nightly"));
    let held = &report.tests[1];
    assert_eq!(held.title, "held");
    assert_eq!((&held.file, &held.path), (&report.tests[0].file, &report.tests[0].path));
    assert!(held.results.is_empty());
  }
}
