//! `CdpElement` handle operations (DOM resolution, click, box model, files).

use ferridriver_cdp_proto::dom::{DescribeNode, ResolveNode, ScrollIntoViewIfNeeded, SetFileInputFiles};
use ferridriver_cdp_proto::page::CreateIsolatedWorld;

use super::*;

impl CdpElement {
  pub(crate) fn session_id(&self) -> Option<Arc<str>> {
    self.session_id.clone()
  }
  async fn send<C: ferridriver_cdp_proto::Command>(&self, command: &C) -> Result<C::Response> {
    self.transport.send(self.session_id.as_deref(), command).await
  }

  /// The object a node is, where `resolve` says to.
  async fn resolve(&self, resolve: &ResolveNode<'_>) -> Result<String> {
    self
      .send(resolve)
      .await?
      .object
      .object_id
      .ok_or_else(|| FerriError::protocol("DOM.resolveNode", "Cannot resolve element"))
  }

  async fn object_id(&self) -> Result<Arc<str>> {
    let node_id = {
      let handles = self.handles.lock().await;
      if let Some(object_id) = &handles.object_id {
        return Ok(Arc::clone(object_id));
      }
      handles.node_id
    };

    let Some(node_id) = node_id else {
      return Err(FerriError::backend("Element handle has neither nodeId nor objectId"));
    };
    let object_id = self
      .resolve(&ResolveNode {
        node_id: Some(node_id),
        ..ResolveNode::default()
      })
      .await?;
    let object_id: Arc<str> = Arc::from(object_id);
    let mut handles = self.handles.lock().await;
    handles.object_id = Some(Arc::clone(&object_id));
    Ok(object_id)
  }

  /// Public accessor for the element's cached `RemoteObjectId`. Resolves
  /// and caches via `DOM.resolveNode` on first call. Used by
  /// [`crate::backend::element_handle_remote`] to hand an
  /// [`crate::js_handle::HandleRemote::Cdp`] payload back to
  /// [`crate::js_handle::JSHandle`] / [`crate::element_handle::ElementHandle`]
  /// at handle-materialization time.
  ///
  /// # Errors
  ///
  /// Returns an error if the element carries neither a cached `node_id`
  /// nor an `object_id` — should not happen for elements freshly
  /// returned from `find_element` / `evaluate_to_element`.
  pub async fn ensure_object_id(&self) -> Result<Arc<str>> {
    self.object_id().await
  }

  /// # Errors
  ///
  /// Returns an error if Chrome rejects `Runtime.callFunctionOn`, the target has closed, or the command
  /// outlives its time budget. Also fails when the element cannot be resolved to an object, or the function
  /// throws.
  pub async fn call_js_fn_value(&self, function: &str) -> Result<Option<serde_json::Value>> {
    let object_id = self.object_id().await?;
    self.call_on(&object_id, function).await
  }

  /// See that the world of the object has the scripts `function` uses.
  async fn provide(&self, object_id: &str, function: &str) -> Result<()> {
    let scripts = crate::selectors::Scripts::of(function);
    let context = scripts::context_of(object_id);
    scripts::provide(&self.transport, self.session_id.as_deref(), context, scripts).await
  }

  /// Call `function` on an object of this session and await the promise it
  /// may answer with. One that answers at once costs nothing for it.
  async fn call_on(&self, object_id: &str, function: &str) -> Result<Option<serde_json::Value>> {
    self.provide(object_id, function).await?;
    let call = CallFunctionOn {
      object_id: Some(object_id),
      function_declaration: function,
      return_by_value: Some(true),
      await_promise: Some(true),
      ..CallFunctionOn::default()
    };
    let answer = self.send(&call).await?;
    remote::value_of(answer.result, answer.exception_details.as_deref())
  }

  /// [`Self::call_js_fn_value`] in the frame's utility world, where the
  /// element is the browser's own and nothing the page put on it (a
  /// framework's own `value` property) is seen. The world is created by
  /// name, so every call reaches the same one.
  ///
  /// `known` is the utility world's execution context when the page
  /// already has it ([`CdpPage::known_utility_context`]): the three round
  /// trips that find the element's frame and ask for its world are then
  /// skipped. A context that has gone since (the document navigated) is
  /// refused by the browser, and the long way is taken.
  ///
  /// # Errors
  ///
  /// Returns an error if Chrome rejects `Runtime.callFunctionOn`, `DOM.describeNode` or
  /// `Page.createIsolatedWorld`, the target has closed, or the command outlives its time budget. Also fails
  /// when the element cannot be resolved, has no document or frame, or the function throws.
  pub async fn call_js_fn_value_in_utility(
    &self,
    function: &str,
    known: Option<i64>,
  ) -> Result<Option<serde_json::Value>> {
    let object_id = self.object_id().await?;
    if let Some(context) = known
      && let Ok(adopted) = self.adopt_into(&object_id, context).await
    {
      return self.call_adopted(&adopted, function).await;
    }
    let root = CallFunctionOn {
      object_id: Some(&object_id),
      function_declaration: "function() { return (this.ownerDocument || this).documentElement; }",
      ..CallFunctionOn::default()
    };
    let root = self.send(&root).await?;
    remote::thrown_in_page(root.exception_details.as_deref())?;
    let root = root
      .result
      .object_id
      .ok_or_else(|| FerriError::target_closed(Some("the element has no document".into())))?;
    let frame_id = self
      .describe(&root)
      .await?
      .frame_id
      .ok_or_else(|| FerriError::protocol("DOM.describeNode", "the document has no frame"))?;
    let world = CreateIsolatedWorld {
      frame_id: &frame_id,
      world_name: Some(UTILITY_WORLD),
      grant_univeral_access: Some(true),
      content_security_policy: None,
    };
    let context = self.send(&world).await?.execution_context_id;
    let adopted = self.adopt_into(&object_id, context).await?;
    self.call_adopted(&adopted, function).await
  }

  async fn describe(&self, object_id: &str) -> Result<ferridriver_cdp_proto::dom::Node> {
    let describe = DescribeNode {
      object_id: Some(object_id),
      ..DescribeNode::default()
    };
    Ok(self.send(&describe).await?.node)
  }

  /// This element's handle in the world of `context`.
  async fn adopt_into(&self, object_id: &str, context: i64) -> Result<String> {
    let node = self.describe(object_id).await?;
    self
      .resolve(&ResolveNode {
        backend_node_id: Some(node.backend_node_id),
        execution_context_id: Some(context),
        ..ResolveNode::default()
      })
      .await
  }

  /// Call `function` on an adopted handle and release it asynchronously so
  /// callers never block on a trailing `Runtime.releaseObject` round trip.
  async fn call_adopted(&self, adopted: &str, function: &str) -> Result<Option<serde_json::Value>> {
    let result = self.call_on(adopted, function).await;
    let transport = Arc::clone(&self.transport);
    let session = self.session_id.clone();
    let adopted_id = adopted.to_string();
    tokio::spawn(async move {
      let _ = transport
        .send(session.as_deref(), &ReleaseObject { object_id: &adopted_id })
        .await;
    });
    result
  }

  /// Set the file list on this `<input type=file>` element. Mirrors
  /// Playwright's `crPage.ts::setInputFilePaths`, which sends
  /// `DOM.setFileInputFiles` with the resolved handle's `objectId` — the
  /// element was resolved through the selector engine in the owning
  /// frame's context immediately before this call, so a stale node
  /// surfaces as a retryable protocol error and the locator funnel
  /// re-resolves instead of reusing a dead reference.
  ///
  /// # Errors
  ///
  /// Returns an error if Chrome rejects `DOM.setFileInputFiles`, the target has closed, or the command
  /// outlives its time budget. Also fails when the element cannot be resolved.
  pub async fn set_input_files(&self, paths: &[String]) -> Result<()> {
    let object_id = self.object_id().await?;
    let set = SetFileInputFiles {
      files: paths,
      object_id: Some(&object_id),
      node_id: None,
      backend_node_id: None,
    };
    self.send(&set).await?;
    Ok(())
  }

  /// # Errors
  ///
  /// Returns an error if Chrome rejects `Runtime.callFunctionOn`, the target has closed, or the command
  /// outlives its time budget. Also fails when the element cannot be resolved.
  pub async fn call_js_fn(&self, function: &str) -> Result<()> {
    let object_id = self.object_id().await?;
    self.provide(&object_id, function).await?;
    let call = CallFunctionOn {
      object_id: Some(&object_id),
      function_declaration: function,
      ..CallFunctionOn::default()
    };
    let answer = self.send(&call).await?;
    remote::thrown_in_page(answer.exception_details.as_deref())
  }

  /// # Errors
  ///
  /// Returns an error if Chrome rejects `DOM.scrollIntoViewIfNeeded`, the target has closed, or the command
  /// outlives its time budget. Also fails when the element cannot be resolved.
  pub async fn scroll_into_view(&self) -> Result<()> {
    // Prefer `objectId` over `nodeId`. CDP's `DOM.scrollIntoViewIfNeeded`
    // accepts either, but the DOM agent's `nodeId` map is keyed on the
    // current document version returned by `DOM.getDocument`. Lazy
    // bootstrap (PERF_AUDIT §M.4) skips that call to save an RTT, so
    // `DOM.requestNode` reports `nodeId: 0` on a fresh page and the
    // caller sees a spurious "Element not found". Routing through
    // the Runtime `objectId` (already resolved by the page-side
    // selector engine) bypasses the DOM-agent state entirely.
    let object_id = self.object_id().await?;
    let scroll = ScrollIntoViewIfNeeded {
      object_id: Some(&object_id),
      ..ScrollIntoViewIfNeeded::default()
    };
    self.send(&scroll).await?;
    Ok(())
  }
}
