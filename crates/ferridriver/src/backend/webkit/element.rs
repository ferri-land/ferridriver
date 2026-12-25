//! Playwright `WebKit` element handle — DOM-node operations addressed
//! by a `Runtime.RemoteObject.objectId` on the page's target session.

use ferridriver_webkit_proto::dom::{DescribeNode, ResolveNode, SetInputFiles};
use ferridriver_webkit_proto::runtime::{CallFunctionOn, RemoteObject};
use serde_json::Value;

use super::connection::Session;
use super::remote;
use crate::error::{FerriError, Result};

/// Element handle for the PW `WebKit` backend.
#[derive(Clone)]
pub struct WebKitElement {
  target: Session,
  object_id: String,
}

impl WebKitElement {
  #[must_use]
  pub fn new(target: Session, object_id: String) -> Self {
    Self { target, object_id }
  }

  /// The backing `Runtime.RemoteObject.objectId`. Used by
  /// `element_handle_remote` when minting a `HandleRemote::WebKit`.
  #[must_use]
  pub fn object_id(&self) -> &str {
    &self.object_id
  }

  /// `Runtime.callFunctionOn` with this element bound as `this` and
  /// passed as the first argument. `return_by_value` controls whether
  /// the reply inlines the value.
  async fn call_fn(&self, function_declaration: &str, return_by_value: bool) -> Result<RemoteObject> {
    let arguments = [remote::by_id(&self.object_id)];
    let answer = self
      .target
      .send(&CallFunctionOn {
        object_id: &self.object_id,
        function_declaration,
        arguments: Some(&arguments),
        return_by_value: Some(return_by_value),
        await_promise: Some(true),
        emulate_user_gesture: Some(true),
        ..Default::default()
      })
      .await?;
    remote::outcome(answer.result, answer.was_thrown)
  }

  /// Run `function_declaration` and return the inlined JSON value.
  async fn call_fn_value(&self, function_declaration: &str) -> Result<Option<Value>> {
    Ok(self.call_fn(function_declaration, true).await?.value)
  }

  /// # Errors
  ///
  /// Returns an error when the `Runtime.callFunctionOn` call fails, or `FerriError::Evaluation`
  /// when `function` throws.
  pub async fn call_js_fn(&self, function: &str) -> Result<()> {
    self.call_fn(function, true).await?;
    Ok(())
  }

  /// # Errors
  ///
  /// Returns an error when the `Runtime.callFunctionOn` call fails, or `FerriError::Evaluation`
  /// when `function` throws.
  pub async fn call_js_fn_value(&self, function: &str) -> Result<Option<Value>> {
    self.call_fn_value(function).await
  }

  /// [`Self::call_js_fn_value`] on this element's node seen from the
  /// utility world execution context `utility`, where nothing the page put
  /// on the element (a framework's own `value` property) is seen.
  pub(crate) async fn call_js_fn_value_in(
    &self,
    utility: &tokio::sync::RwLock<rustc_hash::FxHashMap<String, i64>>,
    function: &str,
  ) -> Result<Option<Value>> {
    let node = self
      .target
      .send(&DescribeNode {
        object_id: &self.object_id,
      })
      .await?;
    let frame_id = node
      .owner_frame_id
      .ok_or_else(|| FerriError::protocol("DOM.describeNode", "the element has no frame"))?;
    let context = utility
      .read()
      .await
      .get(&frame_id)
      .copied()
      .ok_or_else(|| FerriError::protocol("DOM.resolveNode", "the frame has no utility world yet"))?;
    let adopted = self
      .target
      .send(&ResolveNode {
        object_id: Some(&self.object_id),
        execution_context_id: Some(context),
        ..Default::default()
      })
      .await?;
    let adopted = adopted
      .object
      .object_id
      .ok_or_else(|| FerriError::protocol("DOM.resolveNode", "the element is not in the utility world"))?;
    let adopted = Self::new(self.target.clone(), adopted);
    let result = Box::pin(adopted.call_fn_value(function)).await;
    let _ = adopted.release().await;
    result
  }

  /// # Errors
  ///
  /// Returns an error when the `Runtime.callFunctionOn` call fails, or `FerriError::Evaluation`
  /// when `scrollIntoViewIfNeeded` throws.
  pub async fn scroll_into_view(&self) -> Result<()> {
    self.call_fn("function(){this.scrollIntoViewIfNeeded();}", true).await?;
    Ok(())
  }

  /// Set the file list on this `<input type=file>` element via the
  /// `WebKit` Inspector protocol's `DOM.setInputFiles` (the method
  /// Playwright's `wkPage.ts::setInputFilePaths` uses), addressed by
  /// this handle's `objectId`.
  ///
  /// # Errors
  ///
  /// Returns an error when the `DOM.setInputFiles` command fails.
  pub async fn set_input_files(&self, paths: &[String]) -> Result<()> {
    self
      .target
      .send(&SetInputFiles {
        object_id: &self.object_id,
        paths,
      })
      .await?;
    Ok(())
  }

  /// Release the backing remote object (`Runtime.releaseObject`).
  ///
  /// # Errors
  ///
  /// Never fails; a failed `Runtime.releaseObject` is ignored and the `Result` matches the other
  /// backends' signature.
  pub async fn release(&self) -> Result<()> {
    let _ = self
      .target
      .send(&ferridriver_webkit_proto::runtime::ReleaseObject {
        object_id: &self.object_id,
      })
      .await;
    Ok(())
  }
}
