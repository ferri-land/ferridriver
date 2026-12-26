//! Locator retry classification, lazy Playwright call-log formatting, and cold-path trace span setup.

/// The call-log line for a retried attempt, in Playwright's wording:
/// `error:notinviewport` is "element is outside of the viewport",
/// `error:not<state>` is "element is not <state>".
pub(crate) fn action_log_line(msg: &str) -> String {
  // `server/dom.ts::_retryAction`'s lines for `selectOption`'s markers.
  if msg.contains("error:optionsnotfound") {
    return "did not find some options".to_string();
  }
  if msg.contains("error:optionnotenabled") {
    return "option being selected is not enabled".to_string();
  }
  let Some((_, after)) = msg.split_once("error:not") else {
    return msg.strip_prefix("backend error: ").unwrap_or(msg).to_string();
  };
  let state: String = after
    .chars()
    .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
    .collect();
  match state.as_str() {
    "inviewport" => "element is outside of the viewport".to_string(),
    "connected" => "element is not attached to the DOM".to_string(),
    "non-inert" => "element is inert".to_string(),
    "hidden-frame" => "element is inside a hidden frame, retrying".to_string(),
    _ => format!("element is not {state}"),
  }
}

/// Cold-path trace span setup for [`retry_resolve!`]. Kept out of the macro's
/// inline state machine so locator action futures stay compact when tracing is
/// inactive.
pub(crate) async fn begin_locator_trace(
  page: &crate::page::Page,
  selector: &str,
  op: &str,
  extra: serde_json::Value,
) -> Option<crate::trace::ActionSpan> {
  let composite = page.context().map(crate::context::BrowserContext::composite);
  let mut params = serde_json::json!({ "selector": selector });
  if let (Some(dst), Some(src)) = (params.as_object_mut(), extra.as_object()) {
    for (k, v) in src {
      dst.insert(k.clone(), v.clone());
    }
  }
  let span = crate::trace::begin_action(
    composite.as_deref(),
    page.context().map(|context| &context.debugger),
    "Locator",
    op,
    Some(format!("page@{}", page.backend_page_id())),
    params,
  );
  if span.is_some() {
    crate::trace::open_action(page.snapshot_before(span).await).await
  } else {
    None
  }
}

/// The first line of a call log.
pub(crate) fn waiting_for(selector: &str) -> String {
  format!("waiting for {}", crate::locator_generator::as_locator(selector))
}

struct CallLogInner {
  lines: Vec<String>,
  last_line: String,
  retries: usize,
  /// How often `last_line` came again.
  repeated: usize,
}

/// `dom.ts::_retryAction`'s waits before a retry, as its log tells them.
const RETRY_WAITS_MS: [u64; 5] = [0, 20, 100, 100, 500];

/// Lazy Playwright `Call log:` builder. Allocates nothing and skips
/// `as_locator` selector parsing unless the action actually traces, retries,
/// aborts, or times out.
pub(crate) struct LazyCallLog<'a> {
  selector: &'a str,
  op_name: &'a str,
  attempted: bool,
  trial: bool,
  /// What the locator last resolved to.
  found: Option<String>,
  inner: Option<Box<CallLogInner>>,
}

impl<'a> LazyCallLog<'a> {
  pub(crate) fn new(selector: &'a str, op_name: &'a str) -> Self {
    Self {
      selector,
      op_name,
      attempted: false,
      trial: false,
      found: None,
      inner: None,
    }
  }

  pub(crate) fn of_trial(mut self, trial: bool) -> Self {
    self.trial = trial;
    self
  }

  fn attempting(&self) -> Vec<String> {
    let trial = if self.trial { " (trial run)" } else { "" };
    let mut lines = vec![format!("attempting {} action{trial}", self.op_name)];
    lines.extend(self.states().map(|states| format!("  waiting for {states}")));
    lines
  }

  /// What a pointer action waits for the element to be.
  fn states(&self) -> Option<&'static str> {
    match self.op_name {
      "click" | "dblclick" | "tap" | "check" => Some("element to be visible, enabled and stable"),
      "hover" | "dragTo" => Some("element to be visible and stable"),
      _ => None,
    }
  }

  fn ensure_inner(&mut self) -> &mut CallLogInner {
    let selector = self.selector;
    let attempting = if self.attempted { self.attempting() } else { Vec::new() };
    let found = self.found.as_ref().map(|found| format!("  {found}"));
    self.inner.get_or_insert_with(|| {
      let mut lines = vec![waiting_for(selector)];
      lines.extend(found);
      lines.extend(attempting);
      Box::new(CallLogInner {
        lines,
        last_line: String::new(),
        retries: 0,
        repeated: 0,
      })
    })
  }

  pub(crate) fn waiting_line(&mut self) -> &str {
    self.ensure_inner().lines.first().map_or("", String::as_str)
  }

  pub(crate) fn mark_attempted(&mut self) {
    if !self.attempted {
      self.attempted = true;
      let attempting = self.attempting();
      if let Some(inner) = self.inner.as_deref_mut() {
        inner.lines.extend(attempting);
      }
    }
  }

  /// Tell what the locator resolved to, where that is news.
  pub(crate) fn resolved_to(&mut self, found: Option<String>) {
    if found.is_none() || found == self.found {
      return;
    }
    let known = self.inner.is_some();
    self.found = found;
    if known && let Some(found) = self.found.clone() {
      self.push(format!("  {found}"));
    }
  }

  /// Tell of an attempt that failed for `line`. Whether that is news.
  pub(crate) fn record_retry(&mut self, line: &str) -> bool {
    self.mark_attempted();
    let trial = if self.trial { " (trial run)" } else { "" };
    let retrying = format!("retrying {} action{trial}", self.op_name);
    let inner = self.ensure_inner();
    let waited = RETRY_WAITS_MS[inner.retries.min(RETRY_WAITS_MS.len() - 1)];
    let waited_before = inner
      .retries
      .checked_sub(1)
      .map(|n| RETRY_WAITS_MS[n.min(RETRY_WAITS_MS.len() - 1)]);
    inner.retries += 1;
    let news = line != inner.last_line;
    if news {
      inner.lines.push(format!("  {line}"));
      inner.lines.push(retrying);
      inner.last_line.clear();
      inner.last_line.push_str(line);
    } else {
      inner.repeated += 1;
    }
    if waited > 0 && waited_before != Some(waited) {
      inner.lines.push(format!("  waiting {waited}ms"));
    }
    news
  }

  pub(crate) fn push(&mut self, line: String) {
    self.ensure_inner().lines.push(line);
  }

  pub(crate) fn push_aborted(&mut self, error: &crate::error::FerriError) {
    self
      .ensure_inner()
      .lines
      .push(format!("operation was aborted: {error}"));
  }

  pub(crate) fn into_vec(mut self) -> Vec<String> {
    let states = self.states();
    let _ = self.ensure_inner();
    let Some(mut inner) = self.inner else {
      return Vec::new();
    };
    if inner.repeated > 0
      && let Some(states) = states
    {
      inner.lines.push(format!("  {} × waiting for {states}", inner.repeated));
      inner.lines.push(format!("    {}", inner.last_line));
    }
    inner.lines
  }
}

/// Whether a failed attempt is tried again, until the action's timeout:
/// where the element cannot take the action yet, and where it or its
/// document went away under the attempt, a framework having mounted it
/// anew. Playwright's loop resolves and retries both.
///
/// Never once the input was sent, and never for what a script threw.
pub(crate) fn retries(error: &crate::error::FerriError) -> bool {
  use crate::backend::refusal::Refusal;
  matches!(error, crate::error::FerriError::NotActionable(_))
    || matches!(Refusal::of(error), Some(Refusal::NoDocument | Refusal::Stale))
}

/// Whether a question to the page failed because its document changed. It may be
/// asked again, where an action that [`retries`] refuses may have happened.
pub(crate) fn asks_again(error: &crate::error::FerriError) -> bool {
  retries(error) || crate::backend::refusal::Refusal::of(error).is_some_and(crate::backend::refusal::Refusal::is_gone)
}

/// Whether an attempt failed because the element is no longer in its document.
pub(crate) fn is_gone(error: &crate::error::FerriError) -> bool {
  use crate::backend::refusal::Refusal;
  match error {
    crate::error::FerriError::ElementNotFound { .. } => true,
    crate::error::FerriError::NotActionable(reason) => reason.contains("notconnected"),
    _ => matches!(Refusal::of(error), Some(Refusal::Stale)),
  }
}

/// Whether the way to the frame of a selector is wrong, and not only not there yet.
pub(crate) fn never_resolves(error: &crate::error::FerriError) -> bool {
  use crate::error::FerriError;
  matches!(
    error,
    FerriError::InvalidSelector { .. } | FerriError::StrictModeViolation { .. } | FerriError::InvalidState(_)
  )
}

/// What Playwright fails an action of an `ElementHandle` with: no other element takes
/// the place of the one it holds.
pub(crate) fn not_attached() -> crate::error::FerriError {
  crate::error::FerriError::InvalidState("Element is not attached to the DOM".into())
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::error::FerriError;

  #[test]
  fn an_attempt_is_tried_again_while_the_element_may_still_come_round() {
    for error in [
      FerriError::not_actionable("error:notvisible"),
      FerriError::not_actionable("<div></div> intercepts pointer events"),
      FerriError::detached("Frame was detached"),
      FerriError::protocol("CDP", "No node with given id found"),
      FerriError::protocol("CDP", "Cannot find context with specified id"),
    ] {
      assert!(retries(&error), "{error}");
    }
    for error in [
      FerriError::strict("li", 3),
      FerriError::timeout_plain(30_000),
      FerriError::target_closed(None),
      FerriError::closed("the page is closed"),
      FerriError::evaluation("Error: the user was not found"),
      FerriError::backend("boom"),
      FerriError::InputSent {
        action: "click".into(),
        message: "No node with given id found".into(),
      },
    ] {
      assert!(!retries(&error), "{error}");
    }
  }

  #[test]
  fn action_log_line_formats_non_inert_as_inert() {
    assert_eq!(action_log_line("error:notnon-inert"), "element is inert");
    assert_eq!(action_log_line("error:notvisible"), "element is not visible");
    assert_eq!(
      action_log_line("error:notconnected"),
      "element is not attached to the DOM"
    );
    assert_eq!(
      action_log_line("error:notinviewport"),
      "element is outside of the viewport"
    );
  }
}
