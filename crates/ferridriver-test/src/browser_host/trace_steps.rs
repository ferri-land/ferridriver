//! A test's steps in its trace, where the viewer shows them around the calls they made.

use std::sync::{Mutex, PoisonError};

use ferridriver::trace::{ActionSpan, CustomAction, StackFrame};
use ferrijs_test_runner::model::{StepCategory, StepSpan, StepTracer, TracedStep};
use rustc_hash::FxHashMap;

/// Mirrors steps into the recording of one test, for as long as there is one.
#[derive(Default)]
pub(super) struct TraceSteps {
  /// The context whose recording it is, once that has begun.
  composite: Mutex<Option<String>>,
  /// The call that each step is in the trace.
  calls: Mutex<FxHashMap<String, String>>,
}

impl TraceSteps {
  pub(super) fn begin(&self, composite: String) {
    *self.composite.lock().unwrap_or_else(PoisonError::into_inner) = Some(composite);
  }

  /// Mirror no more steps. Answers whether a recording had begun.
  pub(super) fn end(&self) -> bool {
    let mut composite = self.composite.lock().unwrap_or_else(PoisonError::into_inner);
    composite.take().is_some()
  }

  pub(super) fn composite(&self) -> Option<String> {
    self.composite.lock().unwrap_or_else(PoisonError::into_inner).clone()
  }
}

impl StepTracer for TraceSteps {
  fn open(&self, step: &TracedStep<'_>) -> Option<Box<dyn StepSpan>> {
    // The browser's own calls are in the trace already, and so is what was expected of a page.
    let is_value = matches!(step.category, StepCategory::Expect) && step.subtitle.is_none();
    if !step.nests && !is_value {
      return None;
    }
    let composite = self.composite()?;
    let mut calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
    let parent_id = step.parent_step_id.and_then(|parent| calls.get(parent).cloned());
    let stack = step.location.map(|at| StackFrame {
      file: at.file.clone(),
      line: at.line,
      column: at.column,
    });
    let action = CustomAction {
      class: "Test",
      method: match step.category {
        StepCategory::TestStep | StepCategory::PwApi => "step",
        StepCategory::Expect => "expect",
        StepCategory::Fixture => "fixture",
        StepCategory::Hook => "hook",
      },
      title: step.title.to_owned(),
      params: serde_json::json!({}),
      parent_id,
      // A UI that shows both the steps and the trace finds one by the other.
      step_id: Some(step.step_id.to_owned()),
      backdate_ms: step.backdate.as_secs_f64() * 1000.0,
      stack: stack.into_iter().collect(),
    };
    let span = ferridriver::trace::begin_custom_action(&composite, action)?;
    calls.insert(step.step_id.to_owned(), span.call_id().to_owned());
    // One that is told of after it ran has nothing inside it any more.
    let encloses = step.nests && step.backdate.is_zero();
    let outer = encloses.then(|| span.make_current_parent());
    Some(match outer {
      Some(outer) => Box::new(EnclosingSpan { span, outer }),
      None => Box::new(LeafSpan(span)),
    })
  }
}

/// The span of a step that calls were made in.
struct EnclosingSpan {
  span: ActionSpan,
  /// What enclosed the calls before this step did.
  outer: Option<String>,
}

impl StepSpan for EnclosingSpan {
  fn close(self: Box<Self>, error: Option<String>) {
    self.span.finish_message_restoring(error, self.outer);
  }
}

struct LeafSpan(ActionSpan);

impl StepSpan for LeafSpan {
  fn close(self: Box<Self>, error: Option<String>) {
    self.0.finish_message(error);
  }
}
