//! `BiDi` element -- implements element interactions via `SharedReferences`.
//!
//! Uses `script.callFunction` with element as argument for JS operations,
//! and `input.performActions` for user input simulation.

use std::sync::Arc;

use ferridriver_bidi_proto::script::{CallFunction, LocalValue, RemoteValue, ResultOwnership, Target};

use super::remote;
use super::session::BidiSession;
use crate::error::Result;

/// The sandbox ferridriver's own scripts run in where the page's changes
/// to the DOM objects must not reach them.
const UTILITY_SANDBOX: &str = "__ferridriver_utility";

/// Element handle for the `BiDi` backend.
pub struct BidiElement {
  pub(crate) session: Arc<BidiSession>,
  pub(crate) context_id: Arc<str>,
  pub(crate) shared_id: String,
}

impl BidiElement {
  pub(crate) fn new(session: Arc<BidiSession>, context_id: Arc<str>, shared_id: String) -> Self {
    Self {
      session,
      context_id,
      shared_id,
    }
  }

  /// Call a JS function with this element, both as `this` and as its
  /// argument, as CDP's `callFunctionOn` binds it.
  async fn call_in(&self, target: Target, func: &str) -> Result<RemoteValue> {
    self
      .session
      .run(CallFunction {
        function_declaration: func,
        target,
        this: Some(LocalValue::node(&self.shared_id)),
        arguments: Some(&[LocalValue::node(&self.shared_id)]),
        await_promise: true,
        result_ownership: Some(ResultOwnership::None),
        ..Default::default()
      })
      .await
  }

  async fn call_fn(&self, func: &str) -> Result<RemoteValue> {
    self.call_in(Target::context(&*self.context_id), func).await
  }

  /// `Self::call_fn_value` in the frame's utility sandbox, where the
  /// element is the browser's own and nothing the page put on it (a
  /// framework's own `value` property) is seen.
  ///
  /// # Errors
  ///
  /// Returns an error when the `script.callFunction` command in the utility sandbox fails, for
  /// example for a stale shared reference, `FerriError::Evaluation` when the function throws, and
  /// `FerriError::Protocol` when the result cannot be parsed.
  pub async fn call_js_fn_value_in_utility(&self, func: &str) -> Result<Option<serde_json::Value>> {
    let target = Target::sandboxed(&*self.context_id, UTILITY_SANDBOX);
    self.call_in(target, func).await.map(|value| remote::json(&value))
  }

  /// Deterministic content-frame resolution for an `<iframe>` /
  /// `<frame>`: its `contentWindow` serialises as a `window`
  /// `RemoteValue` whose `context` is the child browsing-context id.
  /// Robust for `srcdoc` / `data:` / nested / re-attached frames
  /// (the name/url heuristic is not). `None` if the element hosts no
  /// frame.
  pub(crate) async fn content_frame_context(&self) -> Result<Option<String>> {
    let window = self
      .call_fn("(el) => (el && (el.tagName === 'IFRAME' || el.tagName === 'FRAME')) ? el.contentWindow : null")
      .await?;
    Ok(match window {
      RemoteValue::Window(window) => Some(window.value.context),
      _ => None,
    })
  }

  /// # Errors
  ///
  /// Returns an error when the `script.callFunction` command fails, for example for a stale shared
  /// reference, `FerriError::Evaluation` when the function throws, and `FerriError::Protocol` when
  /// the result cannot be parsed.
  pub async fn call_js_fn(&self, function: &str) -> Result<()> {
    self.call_fn(function).await.map(|_| ())
  }

  /// # Errors
  ///
  /// Returns an error when the `script.callFunction` command fails, for example for a stale shared
  /// reference, `FerriError::Evaluation` when the function throws, and `FerriError::Protocol` when
  /// the result cannot be parsed.
  pub async fn call_js_fn_value(&self, function: &str) -> Result<Option<serde_json::Value>> {
    self.call_fn(function).await.map(|value| remote::json(&value))
  }

  /// # Errors
  ///
  /// Never fails; a `script.callFunction` error is ignored, and the `Result` matches the other
  /// backends' signature.
  pub async fn scroll_into_view(&self) -> Result<()> {
    let _ = self.call_fn(crate::backend::SCROLL_INTO_VIEW_IF_NEEDED).await;
    Ok(())
  }
}
