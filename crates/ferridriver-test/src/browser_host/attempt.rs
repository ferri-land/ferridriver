//! One attempt at a test: its context and page, what is recorded of them, and what a debugger or
//! a report gets to see.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use ferridriver::{Feature, Page};
use ferrijs_test_runner::host::{AttemptEnd, AttemptHost, AttemptStart, FixtureDefs, HostFuture};
use ferrijs_test_runner::model::StepTracer;
use ferrijs_test_runner::worker::RUNTIME_SKIP_MARKER;

use super::artifacts::{
  artifact_file, attachment, capture_screenshot, describe_pending_calls, keep_screenshot, redact_trace,
  screenshot_name, stop_video, take_page_snapshot, write_error_context,
};
use super::resources::{TestBrowserResources, TraceSpec, build_test_fixture_defs};
use super::trace_steps::TraceSteps;
use super::worker::BrowserWorker;
use super::{BrowserHandle, held};
use crate::config::TestConfig;
use crate::debug::DebugTest;
use crate::fixture::FixturePool;
use crate::model::{Attachment, AttachmentBody, TestFailure, TestInfo, TestStatus};

/// The fixtures that a test has a page to record through.
const BROWSER_FIXTURES: &[&str] = &["page", "context", "browser"];

/// A recording, which is written as it is made where even a test that passes keeps it.
pub(super) enum Video {
  Eager(ferridriver::video::VideoRecordingHandle),
  Buffered(ferridriver::video::BufferedRecordingHandle),
}

pub(super) struct BrowserAttempt {
  attempt: u32,
  info: Arc<TestInfo>,
  config: Arc<TestConfig>,
  browser: Arc<BrowserHandle>,
  resources: Arc<TestBrowserResources>,
  requests: Vec<String>,
  needs: Vec<Feature>,
  /// Whom the attempt's browser calls are filed under.
  owner: Arc<str>,
  steps: Arc<TraceSteps>,
  video: Mutex<Option<Video>>,
  /// The page that is recorded.
  recorded: Mutex<Option<Page>>,
  /// Reports each of its browser calls as a step.
  _calls: ferridriver::trace::OwnerObserverGuard,
}

impl BrowserAttempt {
  pub(super) fn new(worker: &BrowserWorker, start: &AttemptStart<'_>) -> Self {
    let test = start.test;
    let info = start.info;
    // The worker may have been given another since it started.
    let settled = info.config_snapshot.as_deref().and_then(super::settings);
    let config = settled.as_ref().unwrap_or(&worker.config);
    let steps = Arc::new(TraceSteps::default());
    // A viewer that follows a running test looks in the folder of the worker that it was told of,
    // which may have another number in the process that the test runs in.
    let folder = if worker.live_traces { 0 } else { worker.id as usize };
    let trace = config.trace.should_record(start.attempt, false).then(|| TraceSpec {
      title: test.id.full_name(),
      // What such a viewer asks for there is `<testId>.json`.
      name: test.id.stable_id(config.run.name.as_deref().unwrap_or_default()),
      traces_dir: crate::artifacts::traces_dir(&config.run.output_dir, folder),
      live: worker.live_traces,
      capture: config.browser.use_options.trace.clone().unwrap_or_default(),
      steps: Arc::clone(&steps),
    });
    if trace.is_some() {
      *held(&info.step_tracer) = Some(Arc::clone(&steps) as Arc<dyn StepTracer>);
    }
    let resources = Arc::new(TestBrowserResources::new(
      Arc::clone(&worker.browser),
      Arc::clone(config),
      test.use_options.clone(),
      info.output_dir.clone(),
      trace,
      Arc::clone(&worker.contexts),
      test.fixture_requests.iter().any(|name| name == "page"),
      worker.heal_hook.clone(),
    ));
    ferridriver::trace::track_pending_calls();
    Self {
      attempt: start.attempt,
      info: Arc::clone(info),
      config: Arc::clone(config),
      browser: Arc::clone(&worker.browser),
      resources,
      requests: test.fixture_requests.clone(),
      needs: crate::needs::of(&test.annotations).unwrap_or_default(),
      owner: Arc::from(info.call_owner()),
      steps,
      video: Mutex::default(),
      recorded: Mutex::default(),
      _calls: crate::api_steps::observe(info),
    }
  }

  /// Skip a test whose browser has told only now that it lacks what the test needs.
  async fn check_needs(&self, pool: &FixturePool) -> Result<(), TestFailure> {
    if self.needs.is_empty() || !pool.requests_any(&self.requests, BROWSER_FIXTURES) {
      return Ok(());
    }
    let browser = pool.get::<ferridriver::Browser>("browser").await?;
    let unmet = crate::needs::unmet_by(&browser, &self.needs);
    let Some(first) = unmet.first().cloned() else {
      return Ok(());
    };
    for reason in unmet {
      self.info.annotate_runtime("skip".to_owned(), Some(reason)).await;
    }
    Err(TestFailure::msg(format!("{RUNTIME_SKIP_MARKER} {first}")))
  }

  /// Open the test's page and record it, where the test has one.
  async fn start_video(&self, pool: &FixturePool) -> Result<(), TestFailure> {
    let wanted = &self.config.video;
    if !wanted.mode.should_record(self.attempt) {
      return Ok(());
    }
    let has_page =
      pool.requests_any(&self.requests, BROWSER_FIXTURES) || self.resources.current_context().await.is_some();
    if !has_page {
      return Ok(());
    }
    let page = Arc::unwrap_or_clone(pool.get::<Page>("page").await?);
    let size = page.viewport_size().map(|size| (size.width, size.height));
    let (width, height) = wanted.frame_size(size);
    let started = if wanted.mode.records_eagerly(self.attempt) {
      let file = artifact_file(&self.info, self.attempt, ferridriver::video::video_extension());
      let recording = ferridriver::video::start_recording(&page, file, width, height, 80);
      recording.await.map(Video::Eager)
    } else {
      let recording = ferridriver::video::start_buffered_recording(&page, width, height, 80);
      recording.await.map(Video::Buffered)
    };
    match started {
      Ok(video) => *held(&self.video) = Some(video),
      Err(error) => tracing::warn!(target: "ferridriver::worker", "video start failed: {error}"),
    }
    *held(&self.recorded) = Some(page);
    Ok(())
  }

  /// The test as a debugger attaches to it. By the name of its context, a client reaches the
  /// pages of the test rather than a new one. There is nothing to look at without a context.
  async fn stopped(&self, error: Option<String>) -> Option<DebugTest> {
    let id = &self.info.test_id;
    let context = self.resources.current_context().await?;
    Some(DebugTest {
      test: id.full_name(),
      location: id.line.map(|line| format!("{}:{line}", id.file)),
      error,
      browser: self.browser.peek()?,
      context: context.name().to_owned(),
      debugger: context.debugger(),
    })
  }

  /// The page to show: the one that was recorded, the test's `page`, or the first of its context.
  async fn page_to_show(&self, pool: &FixturePool) -> Option<Page> {
    let recorded = held(&self.recorded).take();
    if recorded.is_some() {
      return recorded;
    }
    if let Some(page) = pool.try_get_cached::<Page>("page") {
      return Some(Arc::unwrap_or_clone(page));
    }
    let pages = self.resources.current_context().await?.discover_pages().await;
    pages.ok()?.into_iter().next()
  }

  /// Put it with the test's own attachments at once: what comes after may use up the time.
  fn keep(&self, attachment: Attachment) {
    held(&self.info.attachments).push(attachment);
  }

  async fn collect(&self, pool: &FixturePool, end: AttemptEnd<'_>) {
    let has_failed = !matches!(end.status, TestStatus::Passed | TestStatus::Skipped);
    let wanted = &self.config.screenshot;
    let mut screenshot = None;
    if wanted.mode.should_capture(has_failed, self.attempt)
      && let Some(page) = self.page_to_show(pool).await
    {
      screenshot = capture_screenshot(&page, wanted).await;
    }
    if let Some(png) = &screenshot {
      self.keep(keep_screenshot(&self.info, self.attempt, has_failed, png.clone()));
    }

    let video = held(&self.video).take();
    let mut recording = None;
    if let Some(video) = video {
      recording = Box::pin(stop_video(video, &self.info, self.attempt, has_failed)).await;
    }

    let mut errors = held(&self.info.errors).clone();
    if let Some(error) = end.error
      && !errors.iter().any(|kept| kept.message == error.message)
    {
      errors.push(error.clone());
    }
    if let Some(composite) = self.steps.composite() {
      self.record_end(&composite, has_failed, &errors, screenshot);
    }
    if let Some(path) = Box::pin(self.stop_trace(has_failed)).await {
      self.keep(attachment("trace", "application/zip", AttachmentBody::Path(path)));
    }
    if let Some(path) = recording {
      self.keep_video(path, has_failed);
    }
    if has_failed && !errors.is_empty() {
      // An `expect` that failed brings the tree it judged.
      let is_shown = errors.iter().any(|error| error.error_context.is_some());
      let page = if is_shown || std::env::var_os("PLAYWRIGHT_NO_COPY_PROMPT").is_some() {
        None
      } else {
        Box::pin(take_page_snapshot(self.resources.current_context().await)).await
      };
      let secrets = &self.config.run.secrets;
      let context = write_error_context(&self.info, self.attempt, &errors, page.as_deref(), secrets);
      if let Some(context) = context {
        self.keep(context);
      }
    }
  }

  fn keep_video(&self, path: std::path::PathBuf, has_failed: bool) {
    if self.config.video.mode.should_retain(has_failed, self.attempt) {
      self.keep(attachment(
        "video",
        ferridriver::video::video_content_type_of(&path),
        AttachmentBody::Path(path),
      ));
    } else {
      let _ = std::fs::remove_file(path);
    }
  }

  /// Say in the trace what failed, for the viewer's tab of errors, and attach the screenshot
  /// there, as Playwright's runner does.
  fn record_end(&self, composite: &str, has_failed: bool, errors: &[TestFailure], screenshot: Option<Vec<u8>>) {
    if has_failed {
      let id = &self.info.test_id;
      let frame = id.line.map(|line| ferridriver::trace::StackFrame {
        file: id.file.clone(),
        line: u32::try_from(line).unwrap_or_default(),
        column: 0,
      });
      let stack: Vec<_> = frame.into_iter().collect();
      for error in errors {
        ferridriver::trace::record_error(composite, error.message.clone(), stack.clone());
      }
    }
    let Some(png) = screenshot else { return };
    let (name, _) = screenshot_name(has_failed);
    let action = ferridriver::trace::CustomAction {
      class: "Test",
      method: "attach",
      title: format!("attach \"{name}\""),
      params: serde_json::json!({}),
      parent_id: None,
      step_id: None,
      backdate_ms: 0.0,
      stack: Vec::new(),
    };
    if let Some(mut span) = ferridriver::trace::begin_custom_action(composite, action) {
      span.attach(name, "image/png", png);
      span.finish_message(None);
    }
  }

  /// End the recording while its context is there, and write it where the mode keeps it. A test
  /// that failed as it was to has failed: its trace shows that.
  async fn stop_trace(&self, has_failed: bool) -> Option<std::path::PathBuf> {
    if !self.steps.end() {
      return None;
    }
    let context = self.resources.current_context().await?;
    let is_kept = self.config.trace.should_write(self.attempt, has_failed);
    let path = is_kept.then(|| artifact_file(&self.info, self.attempt, "trace.zip"));
    let options = ferridriver::trace::TracingStopOptions { path: path.clone() };
    if let Err(error) = context.tracing().stop().options(options).await {
      tracing::warn!(target: "ferridriver::worker", "trace stop failed: {error}");
      return None;
    }
    redact_trace(&self.config.run.secrets, path.as_deref()?);
    path
  }
}

impl AttemptHost for BrowserAttempt {
  fn fixtures(&self) -> FixtureDefs {
    build_test_fixture_defs(&self.resources)
  }

  fn scope<'a>(&'a self, code: HostFuture<'a, Result<(), TestFailure>>) -> HostFuture<'a, Result<(), TestFailure>> {
    Box::pin(ferridriver::trace::with_call_owner(Arc::clone(&self.owner), code))
  }

  fn prepare<'a>(&'a self, pool: &'a FixturePool) -> HostFuture<'a, Result<(), TestFailure>> {
    Box::pin(async move {
      self.check_needs(pool).await?;
      self.start_video(pool).await?;
      // The `page` fixture makes the context, and a client that is to see the first call has to
      // attach before that.
      if let Some(hook) = crate::debug::debug_hook() {
        self.resources.context().await?;
        if let Some(test) = self.stopped(None).await {
          hook.test_starting(test).await;
        }
      }
      Ok(())
    })
  }

  fn describe_timeout(&self) -> Option<String> {
    let calls = ferridriver::trace::pending_calls(&self.owner, Instant::now());
    let said = describe_pending_calls(&calls, &self.info.config_dir);
    // The runner starts a line for it.
    said.strip_prefix('\n').map(str::to_owned)
  }

  fn body_ended<'a>(&'a self, _pool: &'a FixturePool, end: AttemptEnd<'a>) -> HostFuture<'a, ()> {
    Box::pin(async move {
      ferridriver::trace::forget_pending_calls(&self.owner);
      let (Some(hook), TestStatus::Failed | TestStatus::TimedOut) = (crate::debug::debug_hook(), end.status) else {
        return;
      };
      let said = end.error.map_or_default(|error| error.message.clone());
      if let Some(test) = self.stopped(Some(said)).await {
        hook.test_failed(test).await;
      }
    })
  }

  fn finish<'a>(&'a self, pool: &'a FixturePool, end: AttemptEnd<'a>) -> HostFuture<'a, Vec<Attachment>> {
    Box::pin(async move {
      // The session it published is of this test's context, which the next must not get.
      if let Some(hook) = crate::debug::debug_hook() {
        hook.test_finished().await;
      }
      self.collect(pool, end).await;
      self.resources.close().await;
      ferridriver::trace::forget_pending_calls(&self.owner);
      // One that is gone has no context for the next test, however this one ended.
      if self.browser.try_get().is_some_and(|browser| !browser.is_connected()) {
        self.info.progress.retire_worker();
      }
      Vec::new()
    })
  }
}
