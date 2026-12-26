//! What the reporter of an extension is told: each event of the run as JSON. The mapping is
//! written out, since it is the API of extensions and the types of the runner are not.

use ferridriver_test::model::{AttachmentBody, TestAnnotation, TestFailure, TestId, TestOutcome, TestStep};
use ferridriver_test::reporter::ReporterEvent;
use ferridriver_test::snapshot_record::SnapshotComparison;

/// `event` as a reporter gets it.
pub(crate) fn event_json(event: &ReporterEvent) -> serde_json::Value {
  match event {
    ReporterEvent::RunStarted {
      total_tests,
      num_workers,
      ..
    } => serde_json::json!({
      "type": "runStarted",
      "totalTests": total_tests,
      "workers": num_workers,
    }),
    ReporterEvent::WorkerStarted { worker_id } => serde_json::json!({
      "type": "workerStarted",
      "workerId": worker_id,
    }),
    ReporterEvent::TestStarted { test_id, attempt, .. } => serde_json::json!({
      "type": "testStarted",
      "id": test_id.execution_key(),
      "attempt": attempt,
    }),
    ReporterEvent::StepStarted(step) => serde_json::json!({
      "type": "stepStarted",
      "id": step.test_id.execution_key(),
      "stepId": step.step_id,
      "parentStepId": step.parent_step_id,
      "title": step.title,
      "category": step.category.to_string(),
      "location": step.location.as_ref().map(ToString::to_string),
    }),
    ReporterEvent::StepFinished(step) => serde_json::json!({
      "type": "stepFinished",
      "id": step.test_id.execution_key(),
      "stepId": step.step_id,
      "title": step.title,
      "category": step.category.to_string(),
      "durationMs": u64::try_from(step.duration.as_millis()).unwrap_or(u64::MAX),
      "error": step.error,
    }),
    ReporterEvent::TestFinished { outcome } => serde_json::json!({
      "type": "testFinished",
      "id": outcome.test_id.execution_key(),
      "outcome": outcome_json(outcome),
    }),
    ReporterEvent::RunHookFinished(hook) => serde_json::json!({
      "type": "runHookFinished",
      "workerId": hook.worker_id,
      "error": hook.error,
      "durationMs": u64::try_from(hook.duration.as_millis()).unwrap_or(u64::MAX),
    }),
    ReporterEvent::WorkerFinished { worker_id } => serde_json::json!({
      "type": "workerFinished",
      "workerId": worker_id,
    }),
    ReporterEvent::RunFinished {
      total,
      passed,
      failed,
      skipped,
      flaky,
      duration,
      status,
    } => serde_json::json!({
      "type": "runFinished",
      "status": status.as_str(),
      "totals": {
        "total": total,
        "passed": passed,
        "failed": failed,
        "skipped": skipped,
        "flaky": flaky,
        "durationMs": u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
      },
    }),
    ReporterEvent::TestOutput(output) => serde_json::json!({
      "type": "testOutput",
      "id": output.test_id.execution_key(),
      "stream": if output.stderr { "stderr" } else { "stdout" },
      "text": output.text,
    }),
    ReporterEvent::RunError { error, worker_info } => serde_json::json!({
      "type": "runError",
      "error": error.message,
      "stack": error.stack,
      "workerInfo": worker_info,
    }),
  }
}

/// Maximum size (bytes) of an in-memory image attachment inlined as a
/// `data:` URL.
const INLINE_IMAGE_LIMIT: usize = 2 * 1024 * 1024;

fn format_tag(tag: &str) -> String {
  if tag.starts_with('@') {
    tag.to_string()
  } else {
    format!("@{tag}")
  }
}

fn collect_tags(sources: &[&[TestAnnotation]]) -> Vec<String> {
  let mut out = Vec::new();
  let mut seen = rustc_hash::FxHashSet::default();
  for list in sources {
    for annotation in *list {
      if let TestAnnotation::Tag(tag) = annotation {
        let formatted = format_tag(tag);
        if seen.insert(formatted.clone()) {
          out.push(formatted);
        }
      }
    }
  }
  out
}

fn collect_annotations(sources: &[&[TestAnnotation]]) -> Vec<serde_json::Value> {
  let mut out = Vec::new();
  for list in sources {
    for annotation in *list {
      let (kind, description): (&str, Option<&str>) = match annotation {
        TestAnnotation::Skip { reason, .. } => ("skip", reason.as_deref()),
        TestAnnotation::Fixme { reason, .. } => ("fixme", reason.as_deref()),
        TestAnnotation::Fail { reason, .. } => ("fail", reason.as_deref()),
        TestAnnotation::Slow { reason, .. } => ("slow", reason.as_deref()),
        TestAnnotation::Info { type_name, description } => (type_name.as_str(), Some(description.as_str())),
        TestAnnotation::Tag(_) | TestAnnotation::Only | TestAnnotation::Lock(_) => continue,
      };
      let mut entry = serde_json::json!({ "type": kind });
      if let Some(desc) = description.filter(|d| !d.is_empty()) {
        entry["description"] = serde_json::Value::String(desc.to_string());
      }
      out.push(entry);
    }
  }
  out
}

fn error_json(failure: &TestFailure, test_id: &TestId) -> serde_json::Value {
  let location = failure
    .stack
    .as_deref()
    .and_then(ferridriver_test::reporter::base::parse_error_location)
    .map(|loc| format!("{}:{}:{}", loc.file, loc.line, loc.column))
    .or_else(|| test_id.line.map(|line| format!("{}:{line}", test_id.file)));
  let mut entry = serde_json::json!({
    "message": failure.message,
  });
  if let Some(ref stack) = failure.stack {
    entry["stack"] = serde_json::Value::String(stack.clone());
  }
  if let Some(ref diff) = failure.diff {
    entry["diff"] = serde_json::Value::String(diff.clone());
  }
  if let Some(location) = location {
    entry["location"] = serde_json::Value::String(location);
  }
  if let Some(ref context) = failure.error_context {
    entry["errorContext"] = serde_json::Value::String(context.clone());
  }
  entry
}

fn steps_json(steps: &[TestStep]) -> Vec<serde_json::Value> {
  steps
    .iter()
    .filter(|step| step.category.is_visible())
    .map(|step| {
      let mut entry = serde_json::json!({
        "title": step.title,
        "status": format!("{:?}", step.status).to_ascii_lowercase(),
        "durationMs": u64::try_from(step.duration.as_millis()).unwrap_or(u64::MAX),
      });
      if let Some(ref subtitle) = step.subtitle {
        entry["subtitle"] = serde_json::Value::String(subtitle.clone());
      }
      if let Some(ref error) = step.error {
        entry["error"] = serde_json::Value::String(error.clone());
      }
      if let Some(ref location) = step.location {
        entry["location"] = serde_json::Value::String(location.to_string());
      }
      let nested = steps_json(&step.steps);
      if !nested.is_empty() {
        entry["steps"] = serde_json::Value::Array(nested);
      }
      entry
    })
    .collect()
}

fn snapshots_json(snapshots: &[SnapshotComparison]) -> Vec<serde_json::Value> {
  snapshots
    .iter()
    .map(|snapshot| {
      let mut entry = serde_json::json!({
        "name": snapshot.name,
        "status": snapshot.status,
      });
      if let Some(ratio) = snapshot.diff_ratio {
        entry["diffRatio"] = serde_json::json!(ratio);
      }
      if let Some(pixels) = snapshot.diff_pixels {
        entry["diffPixels"] = serde_json::json!(pixels);
      }
      if let Some(width) = snapshot.width {
        entry["width"] = serde_json::json!(width);
      }
      if let Some(height) = snapshot.height {
        entry["height"] = serde_json::json!(height);
      }
      if let Some(ref message) = snapshot.message {
        entry["message"] = serde_json::Value::String(message.clone());
      }
      if let Some(ref expected) = snapshot.expected {
        entry["expected"] = serde_json::Value::String(expected.clone());
      }
      if let Some(ref actual) = snapshot.actual {
        entry["actual"] = serde_json::Value::String(actual.clone());
      }
      if let Some(ref diff) = snapshot.diff {
        entry["diff"] = serde_json::Value::String(diff.clone());
      }
      entry
    })
    .collect()
}

fn outcome_json(outcome: &TestOutcome) -> serde_json::Value {
  let attachments: Vec<serde_json::Value> = outcome
    .attachments
    .iter()
    .map(|attachment| {
      let mut entry = serde_json::json!({
        "name": attachment.name,
        "contentType": attachment.content_type,
      });
      match &attachment.body {
        AttachmentBody::Path(path) => {
          entry["path"] = serde_json::Value::String(path.display().to_string());
        },
        AttachmentBody::Bytes(bytes) => {
          if attachment.content_type.starts_with("image/") && bytes.len() <= INLINE_IMAGE_LIMIT {
            use base64::Engine as _;
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            entry["dataUrl"] = serde_json::Value::String(format!("data:{};base64,{encoded}", attachment.content_type));
          }
        },
      }
      entry
    })
    .collect();
  let errors: Vec<serde_json::Value> = ferridriver_test::reporter::base::attempt_errors(outcome)
    .into_iter()
    .map(|failure| error_json(failure, &outcome.test_id))
    .collect();
  let steps = steps_json(&outcome.steps);
  let snapshots = snapshots_json(&outcome.snapshots);
  let tags = collect_tags(&[&outcome.annotations]);
  let annotations = collect_annotations(&[&outcome.annotations]);
  let started_at_ms = {
    let ms = outcome.start_epoch_ms();
    (ms > 0).then_some(ms)
  };
  let mut value = serde_json::json!({
    "status": outcome.status.to_string(),
    "outcome": ferridriver_test::model::outcome_kind(&[outcome.status], outcome.expected_status).as_str(),
    "expectedStatus": ferridriver_test::reporter::base::expected_status_str(outcome.expected_status),
    "durationMs": u64::try_from(outcome.duration.as_millis()).unwrap_or(u64::MAX),
    "attempt": outcome.attempt,
    "maxAttempts": outcome.max_attempts,
    "workerIndex": outcome.worker_index,
    "error": outcome.error.as_ref().map(ToString::to_string),
    "errors": errors,
    "steps": steps,
    "snapshots": snapshots,
    "attachments": attachments,
    "stdout": outcome.stdout,
    "stderr": outcome.stderr,
    "tags": tags,
    "annotations": annotations,
  });
  if let Some(ms) = started_at_ms {
    value["startedAtMs"] = serde_json::json!(ms);
  }
  if !outcome.project_name.is_empty() {
    value["project"] = serde_json::Value::String(outcome.project_name.clone());
  }
  value
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;

  use super::*;

  fn sample_steps() -> Vec<TestStep> {
    use std::time::{Duration, SystemTime};

    use ferridriver_test::model::{StepCategory, StepLocation, StepStatus};

    vec![TestStep {
      step_id: "s1".into(),
      parent_step_id: None,
      start_time: SystemTime::UNIX_EPOCH,
      title: "navigate".into(),
      subtitle: Some("https://example.test".into()),
      category: StepCategory::TestStep,
      duration: Duration::from_millis(45),
      status: StepStatus::Passed,
      error: None,
      location: Some(StepLocation {
        file: "tests/hero.spec.ts".into(),
        line: 12,
        column: 5,
      }),
      params: None,
      metadata: None,
      annotations: Vec::new(),
      steps: vec![
        TestStep {
          step_id: "s2".into(),
          parent_step_id: Some("s1".into()),
          start_time: SystemTime::UNIX_EPOCH,
          title: "internal fixture".into(),
          subtitle: None,
          category: StepCategory::Fixture,
          duration: Duration::from_millis(5),
          status: StepStatus::Passed,
          error: None,
          location: None,
          params: None,
          metadata: None,
          annotations: Vec::new(),
          steps: Vec::new(),
        },
        TestStep {
          step_id: "s3".into(),
          parent_step_id: Some("s1".into()),
          start_time: SystemTime::UNIX_EPOCH,
          title: "check title".into(),
          subtitle: None,
          category: StepCategory::TestStep,
          duration: Duration::from_millis(20),
          status: StepStatus::Failed,
          error: Some("mismatch".into()),
          location: None,
          params: None,
          metadata: None,
          annotations: Vec::new(),
          steps: Vec::new(),
        },
      ],
    }]
  }

  fn sample_snapshot() -> SnapshotComparison {
    use ferridriver_test::snapshot_record::{SnapshotComparisonKind, SnapshotStatus};

    let mut snap = SnapshotComparison::new(
      "hero.png".into(),
      SnapshotComparisonKind::Screenshot,
      "hero.png".into(),
      SnapshotStatus::Changed,
    );
    snap.diff_ratio = Some(0.05);
    snap.diff_pixels = Some(120);
    snap.width = Some(800);
    snap.height = Some(600);
    snap.message = Some("120 pixels differ".into());
    snap.expected = Some("hero-expected.png".into());
    snap.actual = Some("hero-actual.png".into());
    snap.diff = Some("hero-diff.png".into());
    snap
  }

  #[test]
  fn an_outcome_has_its_errors_steps_and_snapshots() {
    use std::time::{Duration, SystemTime};

    use ferridriver_test::model::{Attachment, TestStatus};

    let root = tempfile::tempdir().expect("tempdir");
    let primary_error = TestFailure {
      stack: Some("    at tests/hero.spec.ts:22:5".into()),
      diff: Some("- 1\n+ 2".into()),
      error_context: Some("- heading \"Hero\"".into()),
      ..TestFailure::msg("expected 1 to equal 2")
    };
    let soft_error = TestFailure::msg("soft mismatch");
    let attach = |name: &str| Attachment {
      name: name.into(),
      content_type: "image/png".into(),
      body: AttachmentBody::Path(root.path().join(name)),
      step_id: None,
    };

    let outcome = Arc::new(TestOutcome {
      test_id: TestId {
        repeat_each_index: 0,
        file: "tests/hero.spec.ts".into(),
        suite: Some("Hero".into()),
        name: "matches snapshot".into(),
        line: Some(10),
        column: None,
        root_path: None,
      },
      status: TestStatus::Failed,
      duration: Duration::from_millis(250),
      attempt: 2,
      max_attempts: 3,
      error: Some(primary_error.clone()),
      errors: vec![primary_error, soft_error],
      steps: sample_steps(),
      snapshots: vec![sample_snapshot()],
      attachments: vec![
        attach("hero-expected.png"),
        attach("hero-actual.png"),
        attach("hero-diff.png"),
      ],
      annotations: vec![
        TestAnnotation::Tag("visual".into()),
        TestAnnotation::Info {
          type_name: "owner".into(),
          description: "ui".into(),
        },
      ],
      project_name: "webkit".into(),
      worker_index: 3,
      start_time: SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
      ..Default::default()
    });

    let json = event_json(&ReporterEvent::TestFinished { outcome });
    let out = &json["outcome"];

    assert_eq!(out["workerIndex"].as_u64(), Some(3));
    assert_eq!(out["startedAtMs"].as_i64(), Some(1_700_000_000_000));
    assert_eq!(out["project"].as_str(), Some("webkit"));
    assert_eq!(out["tags"], serde_json::json!(["@visual"]));
    assert_eq!(
      out["annotations"],
      serde_json::json!([{ "type": "owner", "description": "ui" }])
    );
    assert!(
      out["error"]
        .as_str()
        .is_some_and(|e| e.contains("expected 1 to equal 2"))
    );
    assert_eq!(out["errors"].as_array().map(Vec::len), Some(2));
    assert_eq!(out["errors"][0]["location"].as_str(), Some("tests/hero.spec.ts:22:5"));
    assert_eq!(out["errors"][0]["diff"].as_str(), Some("- 1\n+ 2"));
    assert_eq!(out["errors"][0]["errorContext"].as_str(), Some("- heading \"Hero\""));
    assert_eq!(out["errors"][1]["message"].as_str(), Some("soft mismatch"));
    assert_eq!(out["steps"].as_array().map(Vec::len), Some(1));
    assert_eq!(out["steps"][0]["subtitle"].as_str(), Some("https://example.test"));
    assert_eq!(out["steps"][0]["steps"].as_array().map(Vec::len), Some(1));
    assert_eq!(out["steps"][0]["steps"][0]["title"].as_str(), Some("check title"));
    assert_eq!(out["snapshots"].as_array().map(Vec::len), Some(1));
    assert_eq!(out["snapshots"][0]["name"].as_str(), Some("hero.png"));
    assert_eq!(out["snapshots"][0]["status"].as_str(), Some("changed"));
    assert_eq!(out["snapshots"][0]["diffRatio"].as_f64(), Some(0.05));
    assert_eq!(out["snapshots"][0]["expected"].as_str(), Some("hero-expected.png"));
  }
}
