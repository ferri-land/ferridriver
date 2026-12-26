//! What an attempt leaves behind: a screenshot, a video, a trace, and the page as text.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::attempt::Video;
use crate::model::{Attachment, AttachmentBody, TestFailure, TestInfo};

/// The first page of the test's context, as an AI-mode aria snapshot,
/// within the five seconds upstream gives it.
pub(super) async fn take_page_snapshot(context: Option<Arc<ferridriver::BrowserContext>>) -> Option<String> {
  let page = context?.discover_pages().await.ok()?.into_iter().next()?;
  let options = ferridriver::options::AriaSnapshotOptions {
    mode: Some(ferridriver::options::AriaSnapshotMode::Ai),
    timeout: Some(5000),
    ..Default::default()
  };
  match page.aria_snapshot().options(options).await {
    Ok(snapshot) => Some(snapshot),
    Err(e) => {
      tracing::debug!(target: "ferridriver::worker", "failed to capture aria snapshot: {e}");
      None
    },
  }
}

/// Rewrite a finished trace without the run's `[secrets]`, so the zip that
/// leaves this machine does not carry them. A failure keeps the trace as
/// recorded rather than losing it, and says so.
pub(super) fn redact_trace(secrets: &[(String, String)], path: &Path) {
  let redactor = ferridriver_trace::redact::Redactor::new(secrets.iter().cloned());
  if redactor.is_empty() {
    return;
  }
  if let Err(e) = ferridriver_trace::redact::rewrite_zip(
    path,
    path,
    &redactor,
    ferridriver_trace::redact::RewriteOptions::default(),
  ) {
    tracing::warn!(target: "ferridriver::worker", "redacting secrets from the trace failed: {e}");
  }
}

/// What a timed-out test was waiting on, as Playwright reports the
/// interrupted action: each call that had not finished, with its call log.
pub(super) fn describe_pending_calls(calls: &[ferridriver::trace::PendingCall], root: &Path) -> String {
  use std::fmt::Write as _;
  let mut out = String::new();
  for call in calls {
    let _ = write!(out, "\n\n{} had not finished", call.title);
    if let Some(at) = &call.location {
      let file = Path::new(&at.file);
      let file = file.strip_prefix(root).unwrap_or(file);
      let _ = write!(out, " ({}:{})", file.display(), at.line);
    }
    if call.log.is_empty() {
      continue;
    }
    out.push_str("\nCall log:");
    // A retrying wait logs the same line on every attempt.
    let mut lines = call.log.iter().peekable();
    while let Some(line) = lines.next() {
      let mut repeats = 1;
      while lines.peek() == Some(&line) {
        lines.next();
        repeats += 1;
      }
      let _ = write!(out, "\n  - {line}");
      if repeats > 1 {
        let _ = write!(out, " (x{repeats})");
      }
    }
  }
  out
}

/// Independent upper bound for failure-screenshot capture so a wedged page
/// never starves video stop, trace stop, or context teardown.
const FAILURE_SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(5);

/// The end-of-test screenshot, taken the way `use: { screenshot }` asks
/// for it. `fullPage` defaults to true here — Playwright's own default
/// is the viewport, but a failure artifact nobody asked to crop is more
/// useful whole; an explicit `fullPage: false` gets the viewport.
///
/// Bounded independently to [`FAILURE_SCREENSHOT_TIMEOUT`] so a hung page
/// does not consume the whole after-hooks budget.
pub(super) async fn capture_screenshot(
  page: &ferridriver::Page,
  wanted: &crate::config::ScreenshotOption,
) -> Option<Vec<u8>> {
  let opts = ferridriver::options::ScreenshotOptions {
    full_page: Some(wanted.full_page.unwrap_or(true)),
    omit_background: wanted.omit_background,
    format: Some(ferridriver::options::ScreenshotFormat::Png),
    timeout: Some(u64::try_from(FAILURE_SCREENSHOT_TIMEOUT.as_millis()).unwrap_or(5_000)),
    ..Default::default()
  };
  ferrijs_test_runner::pause::run_within(
    FAILURE_SCREENSHOT_TIMEOUT,
    ferridriver::trace::unrecorded(std::future::IntoFuture::into_future(page.screenshot().options(opts))),
  )
  .await
  .ok()
  .and_then(Result::ok)
}

/// Sanitize a test name for use as a filename.
pub(super) fn sanitize_filename(name: &str) -> String {
  name
    .chars()
    .map(|c| {
      if c.is_alphanumeric() || c == '-' || c == '_' {
        c
      } else {
        '_'
      }
    })
    .collect()
}

/// `error-context.md` for an attempt that failed with `errors`, and the attachment that points
/// at it.
pub(super) fn write_error_context(
  info: &TestInfo,
  attempt: u32,
  errors: &[TestFailure],
  page_snapshot: Option<&str>,
  secrets: &[(String, String)],
) -> Option<Attachment> {
  let id = &info.test_id;
  let cwd = std::env::current_dir().unwrap_or_default();
  let small = |value: Option<usize>| value.and_then(|value| u32::try_from(value).ok()).unwrap_or_default();
  let content = crate::error_context::build(&crate::error_context::ErrorContextInput {
    title_path: &info.title_path,
    file: &id.file,
    line: small(id.line),
    column: small(id.column),
    errors: &errors.iter().collect::<Vec<_>>(),
    page_snapshot,
    cwd: &cwd,
  })?;
  let redactor = ferridriver_trace::redact::Redactor::new(secrets.iter().cloned());
  let path = info.output_dir.join(format!("error-context-attempt{attempt}.md"));
  let written = std::fs::create_dir_all(&info.output_dir)
    .and_then(|()| std::fs::write(&path, redactor.redact(&content).as_bytes()));
  if let Err(error) = written {
    tracing::warn!(target: "ferridriver::worker", "error context write failed: {error}");
    return None;
  }
  Some(attachment("error-context", "text/markdown", AttachmentBody::Path(path)))
}

pub(super) fn attachment(name: &str, content_type: &str, body: AttachmentBody) -> Attachment {
  Attachment {
    name: name.into(),
    content_type: content_type.into(),
    body,
    step_id: None,
  }
}

/// Where the `kind` of an attempt is written.
pub(super) fn artifact_file(info: &TestInfo, attempt: u32, kind: &str) -> PathBuf {
  let _ = std::fs::create_dir_all(&info.output_dir);
  let name = sanitize_filename(&info.test_id.name);
  info.output_dir.join(format!("{name}-attempt{attempt}.{kind}"))
}

/// End the recording. One that only a failure keeps is encoded only then.
pub(super) async fn stop_video(video: Video, info: &TestInfo, attempt: u32, has_failed: bool) -> Option<PathBuf> {
  let stopped = match video {
    Video::Eager(recording) => recording.stop().await,
    Video::Buffered(recording) if has_failed => {
      let file = artifact_file(info, attempt, ferridriver::video::video_extension());
      recording.encode(file).await
    },
    Video::Buffered(recording) => {
      recording.discard().await;
      return None;
    },
  };
  stopped
    .inspect_err(|error| tracing::warn!(target: "ferridriver::worker", "video stop failed: {error}"))
    .ok()
}

/// The name of the attachment, and the start of that of the file, of a screenshot that is taken
/// at the end.
pub(super) const fn screenshot_name(has_failed: bool) -> (&'static str, &'static str) {
  if has_failed {
    ("screenshot-on-failure", "test-failed")
  } else {
    ("screenshot", "test-passed")
  }
}

/// `png` written beside the test's other output, or carried in the attachment where it cannot be.
pub(super) fn keep_screenshot(info: &TestInfo, attempt: u32, has_failed: bool, png: Vec<u8>) -> Attachment {
  let (name, file) = screenshot_name(has_failed);
  let path = info.output_dir.join(format!("{file}-attempt{attempt}.png"));
  let written = std::fs::create_dir_all(&info.output_dir).and_then(|()| std::fs::write(&path, &png));
  let body = match written {
    Ok(()) => AttachmentBody::Path(path),
    Err(error) => {
      tracing::warn!(target: "ferridriver::worker", "screenshot write failed: {error}");
      AttachmentBody::Bytes(png)
    },
  };
  attachment(name, "image/png", body)
}
