//! `ElementHandle` — `JSHandle` specialisation for DOM elements.
//!
//! Mirrors Playwright's `ElementHandle extends JSHandle`
//! (`packages/playwright-core/src/client/elementHandle.ts`).
//! We use composition instead of inheritance: an `ElementHandle` wraps
//! both a [`JSHandle`] (for lifecycle + evaluate) and an `AnyElement`
//! (for DOM-specific actions that already have per-backend impls
//! threaded through [`crate::actions`]).
//!
//! Phase C's minimum viable surface covers lifecycle + `as_js_handle()`.
//! Phase E bolts the ~25 Playwright DOM action methods on top of this
//! same type.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::action::Action;
use crate::backend::AnyElement;
use crate::error::{FerriError, Result};
use crate::evaluate::PageCall;
use crate::js_handle::{HandleRemote, JSHandle, disposed_error};
use crate::page::Page;
use crate::protocol::{SerializedArgument, SerializedValue, SpecialValue};

/// Monotonic counter for the temp-tag nonce used by
/// [`ElementHandle`]'s action methods. Combined with a process-wide
/// random prefix and the element's own identity, this is unique
/// enough to avoid clashes even when many handles tag concurrently.
static TAG_COUNTER: AtomicU64 = AtomicU64::new(0);

pub use crate::options::BoundingBox;

/// Element-state query accepted by
/// [`ElementHandle::wait_for_element_state`]. Mirrors Playwright's
/// `ElementHandleWaitForElementStateOptions['state']` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementState {
  Visible,
  Hidden,
  Stable,
  Enabled,
  Disabled,
  Editable,
}

impl ElementState {
  #[must_use]
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Visible => "visible",
      Self::Hidden => "hidden",
      Self::Stable => "stable",
      Self::Enabled => "enabled",
      Self::Disabled => "disabled",
      Self::Editable => "editable",
    }
  }

  /// Parse from a Playwright wire string. Returns
  /// [`FerriError::InvalidArgument`] on an unknown value.
  ///
  /// # Errors
  ///
  /// Fails when `s` is not one of the six accepted values.
  pub fn parse(s: &str) -> Result<Self> {
    match s {
      "visible" => Ok(Self::Visible),
      "hidden" => Ok(Self::Hidden),
      "stable" => Ok(Self::Stable),
      "enabled" => Ok(Self::Enabled),
      "disabled" => Ok(Self::Disabled),
      "editable" => Ok(Self::Editable),
      _ => Err(FerriError::invalid_argument(
        "state",
        format!("expected visible|hidden|stable|enabled|disabled|editable, got {s:?}"),
      )),
    }
  }
}

pub(super) fn empty_arg() -> SerializedArgument {
  SerializedArgument {
    value: SerializedValue::Special(SpecialValue::Undefined),
    handles: Vec::new(),
    functions: Vec::new(),
  }
}

fn expect_string(v: &SerializedValue, what: &str) -> Result<String> {
  match v {
    SerializedValue::Str(s) => Ok(s.clone()),
    SerializedValue::Special(SpecialValue::Null | SpecialValue::Undefined) => Ok(String::new()),
    other => Err(FerriError::evaluation(format!(
      "{what}: expected string, got {other:?}"
    ))),
  }
}

fn expect_optional_string(v: &SerializedValue) -> Option<String> {
  match v {
    SerializedValue::Str(s) => Some(s.clone()),
    _ => None,
  }
}

fn expect_bool(v: &SerializedValue, what: &str) -> Result<bool> {
  match v {
    SerializedValue::Bool(b) => Ok(*b),
    other => Err(FerriError::evaluation(format!("{what}: expected bool, got {other:?}"))),
  }
}

/// Handle to a DOM element living in a page.
///
/// Cloneable. Every clone shares the same `disposed` flag via the
/// underlying [`JSHandle`].
#[derive(Clone)]
pub struct ElementHandle {
  page: Page,
  js_handle: JSHandle,
  /// The remote `js_handle` is backed by, held here so the DOM-element
  /// invariant holds by construction rather than by a match on the backing.
  remote: HandleRemote,
  /// Backend element captured at materialisation time. Phase-E action
  /// methods delegate through this to the existing per-backend
  /// `AnyElement::click` / `fill` / etc. helpers rather than
  /// re-resolving the DOM node from the `HandleRemote` on every call.
  /// Carried as `Arc` so clones of `ElementHandle` share the backend
  /// element cheaply.
  element: Arc<AnyElement>,
}

impl ElementHandle {
  /// Construct an `ElementHandle` from an existing backend `AnyElement`.
  /// Called from `Page::query_selector` / `Locator::element_handle` /
  /// etc. once the backend has minted a remote reference.
  ///
  /// # Errors
  ///
  /// Returns an error if the backend element has no addressable handle
  /// (should never happen for elements that came out of `find_element`
  /// / `evaluate_to_element`).
  pub(crate) async fn from_any_element(page: Page, element: AnyElement) -> Result<Self> {
    let remote = crate::backend::element_handle_remote(&element).await?;
    let js_handle = JSHandle::new(page.clone(), remote.clone());
    Ok(Self {
      page,
      js_handle,
      remote,
      element: Arc::new(element),
    })
  }

  /// Construct an `ElementHandle` from an existing [`JSHandle`] plus a
  /// freshly-minted backend `AnyElement`. Used by
  /// [`JSHandle::as_element`] when re-wrapping a `JSHandle` whose
  /// remote turns out to be a DOM node — the handle's disposed flag,
  /// page, and remote are reused so the two views share a lifecycle.
  pub(crate) fn from_js_handle_and_element(
    page: Page,
    js_handle: JSHandle,
    remote: HandleRemote,
    element: AnyElement,
  ) -> Self {
    Self {
      page,
      js_handle,
      remote,
      element: Arc::new(element),
    }
  }

  /// Underlying [`JSHandle`] — exposes lifecycle + evaluate (phase D).
  #[must_use]
  pub fn as_js_handle(&self) -> &JSHandle {
    &self.js_handle
  }

  /// Backend-specific remote reference. `ElementHandle` always wraps
  /// a page-side DOM element, so the underlying `JSHandle` is always
  /// remote-backed. Callers that only need to probe the backing's
  /// remote can go directly to `self.as_js_handle().remote()`; this
  /// helper exists for the common case where the DOM-element
  /// invariant is relied upon.
  #[must_use]
  pub fn remote(&self) -> &HandleRemote {
    &self.remote
  }

  /// Owning page.
  #[must_use]
  pub fn page(&self) -> &Page {
    &self.page
  }

  /// Borrow the backend `AnyElement`. Phase-E action methods use this to
  /// delegate to the per-backend element implementations; phase F's
  /// materialisation helpers use it to round-trip through locator /
  /// frame APIs.
  #[doc(hidden)]
  #[must_use]
  pub fn any_element(&self) -> &AnyElement {
    &self.element
  }

  /// Whether the backing remote has been released.
  #[must_use]
  pub fn is_disposed(&self) -> bool {
    self.js_handle.is_disposed()
  }

  /// Release the remote object. See [`JSHandle::dispose`] for semantics.
  ///
  /// # Errors
  ///
  /// Forwards the backend's dispose error. Idempotent.
  pub async fn dispose(&self) -> Result<()> {
    self.js_handle.dispose().await
  }

  /// Short-circuit helper for phase-E action methods: returns
  /// [`crate::error::FerriError::TargetClosed`] with the Playwright
  /// `"JSHandle is disposed"` message when this handle has already
  /// been released.
  ///
  /// # Errors
  ///
  /// Returns the disposed-handle error if [`Self::is_disposed`].
  pub(crate) fn ensure_live(&self) -> Result<()> {
    if self.is_disposed() {
      return Err(disposed_error());
    }
    Ok(())
  }

  // ── Content reads (Phase E) ────────────────────────────────────────────

  /// Playwright: `elementHandle.innerHTML(): Promise<string>`.
  ///
  /// # Errors
  ///
  /// Forwards page-side / protocol errors; raises disposed-handle
  /// when [`Self::is_disposed`].
  pub async fn inner_html(&self) -> Result<String> {
    self.ensure_live()?;
    let result = self
      .js_handle
      .evaluate_serialized("el => el.innerHTML", empty_arg(), Some(true))
      .await?;
    expect_string(&result, "innerHTML")
  }

  /// Playwright: `elementHandle.innerText(): Promise<string>`.
  ///
  /// # Errors
  ///
  /// See [`Self::inner_html`].
  pub async fn inner_text(&self) -> Result<String> {
    self.ensure_live()?;
    let result = self
      .js_handle
      .evaluate_serialized(
        "el => { \
          if (el.namespaceURI !== 'http://www.w3.org/1999/xhtml') throw new Error('Node is not an HTMLElement'); \
          return el.innerText; \
        }",
        empty_arg(),
        Some(true),
      )
      .await?;
    expect_string(&result, "innerText")
  }

  /// Playwright: `elementHandle.textContent(): Promise<string | null>`.
  ///
  /// # Errors
  ///
  /// See [`Self::inner_html`].
  pub async fn text_content(&self) -> Result<Option<String>> {
    self.ensure_live()?;
    let result = self
      .js_handle
      .evaluate_serialized("el => el.textContent", empty_arg(), Some(true))
      .await?;
    Ok(expect_optional_string(&result))
  }

  /// Playwright: `elementHandle.getAttribute(name): Promise<string | null>`.
  ///
  /// # Errors
  ///
  /// See [`Self::inner_html`].
  pub async fn get_attribute(&self, name: impl AsRef<str>) -> Result<Option<String>> {
    self.get_attribute_named(name.as_ref()).await
  }

  async fn get_attribute_named(&self, name: &str) -> Result<Option<String>> {
    self.ensure_live()?;
    // Inline the attribute name as a JSON-escaped literal so special
    // characters (quotes, colons) don't break the function source.
    // Playwright's equivalent path uses the utility script's arg
    // marshaling for this; phase-D's multi-arg support is pending so
    // we inline.
    let escaped = serde_json::to_string(name).unwrap_or_else(|_| "\"\"".into());
    let expr = format!("el => el.getAttribute({escaped})");
    let result = self
      .js_handle
      .evaluate_serialized(&expr, empty_arg(), Some(true))
      .await?;
    Ok(expect_optional_string(&result))
  }

  /// Playwright: `elementHandle.inputValue(): Promise<string>`. Works
  /// on `<input>`, `<textarea>`, and `<select>` — throws on anything
  /// else, matching Playwright's server-side check.
  ///
  /// # Errors
  ///
  /// Returns [`FerriError::Evaluation`] when called on a non-input
  /// element (wire error from the page).
  pub async fn input_value(&self) -> Result<String> {
    self.ensure_live()?;
    self.page().inner().ensure_engine_injected().await?;
    let result = self
      .js_handle
      .evaluate_serialized(
        "node => {\
          const el = window.__fd.retarget(node, 'follow-label') || node;\
          if (el.nodeName === 'INPUT' || el.nodeName === 'TEXTAREA' || el.nodeName === 'SELECT') return el.value || '';\
          throw new Error('Node is not an <input>, <textarea> or <select> element');\
        }",
        empty_arg(),
        Some(true),
      )
      .await?;
    expect_string(&result, "inputValue")
  }

  // ── State predicates (Phase E) ─────────────────────────────────────────

  async fn eval_bool(&self, expr: &str, what: &str) -> Result<bool> {
    self.ensure_live()?;
    let result = self
      .js_handle
      .evaluate_serialized(expr, empty_arg(), Some(true))
      .await?;
    expect_bool(&result, what)
  }

  /// Playwright: `elementHandle.isVisible(): Promise<boolean>`.
  ///
  /// # Errors
  ///
  /// See [`Self::inner_html`].
  pub async fn is_visible(&self) -> Result<bool> {
    self.element_state("visible").await
  }

  /// Playwright: `elementHandle.isHidden(): Promise<boolean>`.
  ///
  /// # Errors
  ///
  /// See [`Self::inner_html`].
  pub async fn is_hidden(&self) -> Result<bool> {
    self.element_state("hidden").await
  }

  /// Playwright: `elementHandle.isDisabled(): Promise<boolean>`: native
  /// `disabled`, a disabled `<fieldset>`, or `aria-disabled` on a role
  /// that takes it.
  ///
  /// # Errors
  ///
  /// See [`Self::inner_html`].
  pub async fn is_disabled(&self) -> Result<bool> {
    self.element_state("disabled").await
  }

  /// Playwright: `elementHandle.isEnabled(): Promise<boolean>`.
  ///
  /// # Errors
  ///
  /// See [`Self::inner_html`].
  pub async fn is_enabled(&self) -> Result<bool> {
    self.element_state("enabled").await
  }

  /// Playwright: `elementHandle.isChecked(): Promise<boolean>`. Honors
  /// ARIA `aria-checked` in addition to native `input[type=checkbox|radio]`.
  ///
  /// # Errors
  ///
  /// See [`Self::inner_html`].
  pub async fn is_checked(&self) -> Result<bool> {
    // Same funnel as `Locator::is_checked`: the injected
    // `getChecked` retargets through `follow-label` and understands
    // every `aria-checked` role, not just `aria-checked="true"` on the
    // element itself.
    let fd = self.page().inner().injected_script().await?;
    self
      .eval_bool(&format!("el => {fd}.getChecked(el) === true"), "isChecked")
      .await
  }

  /// Playwright: `elementHandle.isEditable(): Promise<boolean>`: enabled
  /// and not read-only, `aria-readonly` included. An element that cannot
  /// be edited at all is an error, as upstream.
  ///
  /// # Errors
  ///
  /// See [`Self::inner_html`].
  pub async fn is_editable(&self) -> Result<bool> {
    self.element_state("editable").await
  }

  /// `injected.elementState(el, state)`, through the same engine the
  /// locator form uses.
  async fn element_state(&self, state: &str) -> Result<bool> {
    self.page().inner().ensure_engine_injected().await?;
    self
      .eval_bool(
        &format!(
          "el => window.__fd.elementState(el, {}) === true",
          serde_json::json!(state)
        ),
        state,
      )
      .await
  }

  // ── Geometry (Phase E) ────────────────────────────────────────────────

  /// Playwright: `elementHandle.boundingBox(): Promise<BoundingBox | null>`.
  /// Returns `None` when the element is detached or has no box
  /// (`display: none`).
  ///
  /// # Errors
  ///
  /// See [`Self::inner_html`].
  pub async fn bounding_box(&self) -> Result<Option<BoundingBox>> {
    self.ensure_live()?;
    let result = self
      .js_handle
      .evaluate_serialized(
        &format!("el => ({}).call(el)", crate::screenshotter::MAIN_FRAME_BOX_FN),
        empty_arg(),
        Some(true),
      )
      .await?;
    let found = result.to_json_like().unwrap_or_default();
    let frame = if found["foreign"] == true {
      self.owner_frame().await?
    } else {
      None
    };
    crate::screenshotter::box_on_screen(self.page().inner(), frame, &found).await
  }

  /// What tells this `<option>` from the others of its `<select>`, and from
  /// those of another.
  pub(crate) async fn option_descriptor(&self) -> Result<crate::options::SelectOptionValue> {
    let described = "option => JSON.stringify({ value: option.value, label: option.label, index: option.index })";
    let described = self
      .js_handle
      .evaluate_serialized(described, empty_arg(), Some(true))
      .await?;
    Ok(serde_json::from_str(described.as_str().unwrap_or("{}"))?)
  }

  /// The selector a developer would write for this element of `frame`.
  ///
  /// # Errors
  ///
  /// When the frame or the element is gone, or no selector could be made.
  pub async fn generated_selector(&self, frame: &crate::frame::Frame) -> Result<String> {
    let frame_id = frame.child_id();
    crate::selectors::ensure_devtools_support(self.page().inner(), frame_id.as_deref()).await?;
    let selector = self
      .js_handle
      .evaluate_serialized("el => window.__fd.generateSelector(el)", empty_arg(), Some(true))
      .await?;
    let selector = selector.as_str().filter(|selector| !selector.is_empty());
    selector
      .map(str::to_owned)
      .ok_or_else(|| FerriError::invalid_state("Unable to generate locator for the frame of the element"))
  }

  /// Playwright: `elementHandle.evaluate(pageFunction, arg?): Promise<R>`.
  /// The function is called with the element, then with the argument.
  ///
  /// # Errors
  ///
  /// See [`JSHandle::evaluate`].
  #[track_caller]
  pub fn evaluate<'a, T: serde::de::DeserializeOwned + 'a>(
    &self,
    fn_source: impl AsRef<str>,
  ) -> Action<'a, PageCall, T> {
    let fn_source = fn_source.as_ref();
    self.js_handle.evaluate(fn_source)
  }

  /// Playwright: `elementHandle.evaluateHandle(pageFunction, arg?):
  /// Promise<JSHandle>`: [`Self::evaluate`] with the result kept in the
  /// page.
  ///
  /// # Errors
  ///
  /// See [`JSHandle::evaluate`].
  #[track_caller]
  pub fn evaluate_handle(&self, fn_source: impl AsRef<str>) -> Action<'static, PageCall, JSHandle> {
    self.evaluate_handle_action(fn_source.as_ref())
  }

  #[track_caller]
  fn evaluate_handle_action(&self, fn_source: &str) -> Action<'static, PageCall, JSHandle> {
    self.js_handle.evaluate_handle(fn_source)
  }

  // ── $eval / $$eval (Playwright: elementHandle.$eval / $$eval) ──────────

  /// Playwright: `elementHandle.$eval(selector, pageFunction, arg?): Promise<R>`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Resolves `selector` inside this element's subtree, then calls the
  /// user function with the matched element as the first argument.
  /// Throws when no element matches the selector (same as Playwright).
  ///
  /// # Errors
  ///
  /// Returns [`FerriError::Evaluation`] when the selector matches
  /// nothing or the user function throws.
  #[track_caller]
  pub fn eval_on_selector<'a, T: serde::de::DeserializeOwned + 'a>(
    &self,
    selector: impl AsRef<str>,
    fn_source: impl AsRef<str>,
  ) -> Action<'a, PageCall, T> {
    let selector = selector.as_ref();
    let fn_source = fn_source.as_ref();
    let element = self.clone();
    let (selector, fn_source) = (selector.to_string(), fn_source.to_string());
    crate::evaluate::call_for(move |arg, ()| async move {
      element.eval_on_selector_serialized(&selector, &fn_source, arg).await
    })
  }

  /// [`Self::eval_on_selector`] for callers holding an already
  /// serialized argument (the bindings).
  ///
  /// # Errors
  ///
  /// See [`Self::eval_on_selector`].
  pub async fn eval_on_selector_serialized(
    &self,
    selector: &str,
    fn_source: &str,
    arg: SerializedArgument,
  ) -> Result<SerializedValue> {
    self.ensure_live()?;
    if crate::locator::enters_frame(selector) {
      let below = self.below(selector).await?;
      let result = below
        .frame
        .eval_on_selector_serialized(&below.selector, fn_source, arg, None)
        .await;
      self.temp_untag().await;
      return result;
    }
    let found = self.subtree_query(selector).await?;
    let sel_escaped = serde_json::to_string(selector)?;
    // Probe expression returns the matched element as a handle or
    // throws — identical error shape to Playwright's server-side
    // evalOnSelector handler.
    let probe = format!(
      "el => {{ const r = {found}[0]; \
        if (!r) throw new Error('Failed to find element matching selector ' + JSON.stringify({sel_escaped})); \
        return r; }}"
    );
    let match_handle = self
      .js_handle
      .evaluate_handle_serialized(&probe, SerializedArgument::default(), Some(true))
      .await
      .map_err(|error| crate::selectors::thrown_over(selector, error))?;
    let result = match_handle.evaluate_serialized(fn_source, arg, None).await;
    // Best-effort intermediate cleanup — do not let a dispose error
    // mask the primary outcome.
    let _ = match_handle.dispose().await;
    result
  }

  /// Playwright: `elementHandle.$$eval(selector, pageFunction, arg?): Promise<R>`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Resolves every descendant matching `selector` as an array, then
  /// calls the user function with that array as the first argument.
  /// Unlike `$eval`, an empty match is not an error — the user
  /// function receives an empty array.
  ///
  /// # Errors
  ///
  /// Returns an error only when the user function throws or the
  /// protocol call fails.
  #[track_caller]
  pub fn eval_on_selector_all<'a, T: serde::de::DeserializeOwned + 'a>(
    &self,
    selector: impl AsRef<str>,
    fn_source: impl AsRef<str>,
  ) -> Action<'a, PageCall, T> {
    let selector = selector.as_ref();
    let fn_source = fn_source.as_ref();
    let element = self.clone();
    let (selector, fn_source) = (selector.to_string(), fn_source.to_string());
    crate::evaluate::call_for(move |arg, ()| async move {
      element
        .eval_on_selector_all_serialized(&selector, &fn_source, arg)
        .await
    })
  }

  /// [`Self::eval_on_selector_all`] for callers holding an already
  /// serialized argument (the bindings).
  ///
  /// # Errors
  ///
  /// See [`Self::eval_on_selector_all`].
  pub async fn eval_on_selector_all_serialized(
    &self,
    selector: &str,
    fn_source: &str,
    arg: SerializedArgument,
  ) -> Result<SerializedValue> {
    self.ensure_live()?;
    if crate::locator::enters_frame(selector) {
      let below = self.below(selector).await?;
      let result = below
        .frame
        .eval_on_selector_all_serialized(&below.selector, fn_source, arg, None)
        .await;
      self.temp_untag().await;
      return result;
    }
    let probe = format!("el => {}", self.subtree_query(selector).await?);
    let array_handle = self
      .js_handle
      .evaluate_handle_serialized(&probe, SerializedArgument::default(), Some(true))
      .await
      .map_err(|error| crate::selectors::thrown_over(selector, error))?;
    let result = array_handle.evaluate_serialized(fn_source, arg, None).await;
    let _ = array_handle.dispose().await;
    result
  }

  // ── $ / $$ (Playwright: elementHandle.$ / $$) ─────────────────────────

  /// The array of what `selector` matches below `el`, as an expression for
  /// a function of this element.
  async fn subtree_query(&self, selector: &str) -> Result<String> {
    let parts = self.page().inner().shared().selectors().parts_json(selector)?;
    self.page().inner().ensure_engine_injected().await?;
    Ok(format!("window.__fd._exec({parts}, el)"))
  }

  /// Playwright: `elementHandle.$(selector): Promise<ElementHandle | null>`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Resolves the first descendant matching `selector` inside this
  /// element's subtree, returning a pinned [`ElementHandle`] or `None`
  /// when nothing matches.
  ///
  /// # Errors
  ///
  /// Returns [`FerriError::Evaluation`] / backend error on protocol
  /// failure; the disposed-handle error when [`Self::is_disposed`].
  pub async fn query_selector(&self, selector: impl AsRef<str>) -> Result<Option<ElementHandle>> {
    self.query_selector_named(selector.as_ref()).await
  }

  async fn query_selector_named(&self, selector: &str) -> Result<Option<ElementHandle>> {
    self.ensure_live()?;
    if crate::locator::enters_frame(selector) {
      let found = self.below(selector).await?.element_handle().await;
      self.temp_untag().await;
      return match found {
        Ok(handle) => Ok(Some(handle)),
        Err(FerriError::ElementNotFound { .. }) => Ok(None),
        Err(error) => Err(error),
      };
    }
    let expr = format!("el => {}[0] ?? null", self.subtree_query(selector).await?);
    let handle = self
      .js_handle
      .evaluate_handle_serialized(&expr, SerializedArgument::default(), Some(true))
      .await
      .map_err(|error| crate::selectors::thrown_over(selector, error))?;
    if let Some(eh) = handle.as_element() {
      return Ok(Some(eh));
    }
    // Null match (or a non-node, which querySelector never yields) —
    // release the intermediate handle and report no match.
    let _ = handle.dispose().await;
    Ok(None)
  }

  /// Playwright: `elementHandle.$$(selector): Promise<ElementHandle[]>`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Resolves every descendant matching `selector` in document order,
  /// returning one pinned [`ElementHandle`] per match. An empty match
  /// is not an error.
  ///
  /// # Errors
  ///
  /// Returns [`FerriError::Evaluation`] / backend error on protocol
  /// failure; the disposed-handle error when [`Self::is_disposed`].
  pub async fn query_selector_all(&self, selector: impl AsRef<str>) -> Result<Vec<ElementHandle>> {
    self.query_selector_all_named(selector.as_ref()).await
  }

  async fn query_selector_all_named(&self, selector: &str) -> Result<Vec<ElementHandle>> {
    self.ensure_live()?;
    if crate::locator::enters_frame(selector) {
      let found = self.below(selector).await?.element_handles().await;
      self.temp_untag().await;
      return found;
    }
    let expr = format!("el => {}", self.subtree_query(selector).await?);
    let array_handle = self
      .js_handle
      .evaluate_handle_serialized(&expr, SerializedArgument::default(), Some(true))
      .await
      .map_err(|error| crate::selectors::thrown_over(selector, error))?;
    // The array's own enumerable properties are its numeric indices;
    // each indexed property handle is a DOM element. Non-element
    // properties (e.g. `length`, which is non-enumerable on arrays and
    // thus excluded) are skipped via `as_element`.
    let props = array_handle.get_properties().await?;
    let mut out = Vec::with_capacity(props.len());
    for (_key, prop) in props {
      match prop.as_element() {
        Some(eh) => out.push(eh),
        None => {
          let _ = prop.dispose().await;
        },
      }
    }
    let _ = array_handle.dispose().await;
    Ok(out)
  }

  // ── Frame accessors (Playwright: elementHandle.ownerFrame / contentFrame) ──

  /// Playwright: `elementHandle.ownerFrame(): Promise<Frame | null>`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Returns the [`crate::frame::Frame`] this element belongs to, or
  /// `None` if the element is detached.
  ///
  /// # Errors
  ///
  /// Forwards backend error on protocol failure / page-side exception.
  pub async fn owner_frame(&self) -> Result<Option<crate::frame::Frame>> {
    self.ensure_live()?;
    let nonce = TAG_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = "const document = node.nodeType === 9 ? node : node.ownerDocument; \
      const root = document && document.defaultView ? document.documentElement : null;";
    // What is no longer in a document still belongs to the one it was made
    // in, and what was put into another page's to that page's.
    let tag = format!("node => {{ {root} if (root) root.setAttribute('data-fd-owner', '{nonce:x}'); return !!root; }}");
    let ask = async |script: &str| {
      let argument = SerializedArgument::default();
      self.js_handle.evaluate_serialized(script, argument, Some(true)).await
    };
    if !matches!(ask(&tag).await?, SerializedValue::Bool(true)) {
      return Ok(None);
    }
    let selector = format!("[data-fd-owner='{nonce:x}']");
    let own = self.page();
    let others = own.context().map_or_default(crate::context::BrowserContext::pages);
    let mut owner = None;
    'pages: for page in std::iter::once(own).chain(&others) {
      for frame in page.frames() {
        let locator = frame.locator(&selector).finding_hidden();
        if locator.count().await.is_ok_and(|found| found > 0) {
          owner = Some(frame);
          break 'pages;
        }
      }
    }
    let _ = ask(&format!(
      "node => {{ {root} if (root) root.removeAttribute('data-fd-owner'); }}"
    ))
    .await;
    Ok(owner)
  }

  /// Playwright: `elementHandle.contentFrame(): Promise<Frame | null>`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Returns the child [`crate::frame::Frame`] hosted inside this
  /// element when it is an `<iframe>` / `<frame>`; `None` otherwise.
  ///
  /// Resolution is deterministic on every backend: CDP and `WebKit` map
  /// the element to its `contentFrameId` via `DOM.describeNode`, `BiDi`
  /// reads the `contentWindow`'s browsing-context id. The frame-cache
  /// name/`id`/`src` heuristic remains only as a last-resort fallback
  /// (a backend that ever fails to describe the node), covering unnamed
  /// / `srcdoc` / `data:` iframes through the protocol paths above.
  ///
  /// # Errors
  ///
  /// Forwards backend error on protocol failure / page-side exception.
  pub async fn content_frame(&self) -> Result<Option<crate::frame::Frame>> {
    self.ensure_live()?;
    #[cfg(feature = "webdriver")]
    if let AnyElement::WebDriver(element) = &*self.element {
      return Ok(
        element
          .page
          .content_frame_id(&element.reference.id)
          .await?
          .map(|frame_id| crate::frame::Frame::new(self.page().clone(), std::sync::Arc::from(frame_id))),
      );
    }
    // Deterministic first: the browser maps the iframe element to its real
    // content-frame id (robust for unnamed / `srcdoc` / `data:` / churned
    // iframes). Backends that cannot answer `None` and we fall through to
    // the name/url cache heuristic below.
    if let Some(remote) = self.js_handle.remote()
      && let Ok(Some(fid)) = self.page().inner().content_frame_id(remote).await
    {
      return Ok(Some(crate::frame::Frame::new(
        self.page().clone(),
        std::sync::Arc::from(fid.as_str()),
      )));
    }
    // BiDi deterministic path: the iframe's `contentWindow` serialises
    // with its child browsing-context id (works for srcdoc / data: /
    // nested / re-attached, unlike the name/url heuristic).
    #[cfg(feature = "webdriver")]
    if let AnyElement::Bidi(be) = &*self.element
      && let Ok(Some(ctx)) = be.content_frame_context().await
    {
      return Ok(Some(crate::frame::Frame::new(
        self.page().clone(),
        std::sync::Arc::from(ctx.as_str()),
      )));
    }
    let probe = self
      .js_handle
      .evaluate_serialized(
        "el => { \
          if (!el) return null; \
          const tag = el.tagName; \
          if (tag !== 'IFRAME' && tag !== 'FRAME') return null; \
          return { name: el.getAttribute('name') || '', id: el.id || '', src: el.src || '' }; \
        }",
        SerializedArgument::default(),
        Some(true),
      )
      .await?;
    let SerializedValue::Object { entries, .. } = probe else {
      return Ok(None);
    };
    let find = |key: &str| -> String {
      entries
        .iter()
        .find(|e| e.k == key)
        .and_then(|e| match &e.v {
          SerializedValue::Str(s) => Some(s.clone()),
          _ => None,
        })
        .unwrap_or_default()
    };
    let name = find("name");
    let id = find("id");
    let src = find("src");
    let page = self.page();
    // Walk the frame cache looking for a child frame whose name or
    // URL lines up with the iframe's attributes. The main-frame
    // attribution is skipped explicitly — an iframe's content frame
    // is always a child of the current frame, never the main one.
    let main_id = page.with_frame_cache(crate::frame_cache::FrameCache::main_frame_id);
    let match_id = page.with_frame_cache(|c| {
      c.all_frame_ids().into_iter().filter(|fid| *fid != main_id).find(|fid| {
        let rec = c.record(fid);
        let Some(rec) = rec else { return false };
        (!name.is_empty() && rec.info.name == name)
          || (!id.is_empty() && rec.info.name == id)
          || (!src.is_empty() && rec.info.url == src)
      })
    });
    Ok(match_id.map(|fid| crate::frame::Frame::new(page.clone(), fid)))
  }

  // ── wait_for_element_state / wait_for_selector (Playwright parity) ─────

  /// Playwright: `elementHandle.waitForElementState(state, options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Polls the element's state via the injected engine's
  /// `checkElementStates` helper until it matches `state` or the
  /// timeout fires.
  ///
  /// Polling cadence mirrors the locator's `RETRY_BACKOFFS_MS` schedule
  /// (`0, 0, 20, 50, 100, 100, 500`) capped at the last value.
  ///
  /// # Errors
  ///
  /// Returns [`FerriError::Timeout`] when the deadline passes without
  /// the state matching; forwards backend / page-side errors otherwise.
  #[track_caller]
  pub fn wait_for_element_state(
    &self,
    state: ElementState,
  ) -> crate::action::Action<'static, crate::options::TimeoutOptions, ()> {
    let handle = self.clone();
    crate::action::Action::new(move |options: crate::options::TimeoutOptions| {
      Box::pin(async move { handle.wait_for_element_state_impl(state, options.timeout).await })
    })
  }

  async fn wait_for_element_state_impl(&self, state: ElementState, timeout_ms: Option<u64>) -> Result<()> {
    self
      .retry(&format!("wait for {}", state.as_str()), timeout_ms, || async {
        crate::actions::check_states(self.any_element(), self.page().inner(), &[state.as_str()]).await
      })
      .await
  }

  /// Playwright: `elementHandle.waitForSelector(selector, options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Looks for `selector` within this element's subtree
  /// until it returns a non-null result or the timeout fires. Returns
  /// `None` only for the `state: 'detached' | 'hidden'` variants; our
  /// MVP implements the default `state: 'visible' | 'attached'` path —
  /// polling until the element is present — and returns the resolved
  /// handle.
  ///
  /// # Errors
  ///
  /// Returns [`FerriError::Timeout`] when the deadline passes without
  /// the selector matching.
  #[track_caller]
  pub fn wait_for_selector(
    &self,
    selector: impl AsRef<str>,
  ) -> crate::action::Action<'static, crate::options::WaitOptions, Option<ElementHandle>> {
    self.wait_for_selector_action(selector.as_ref())
  }

  #[track_caller]
  fn wait_for_selector_action(
    &self,
    selector: &str,
  ) -> crate::action::Action<'static, crate::options::WaitOptions, Option<ElementHandle>> {
    let (handle, selector) = (self.clone(), selector.to_owned());
    crate::action::Action::new(move |options: crate::options::WaitOptions| {
      Box::pin(async move { handle.wait_for_selector_impl(&selector, options).await })
    })
  }

  async fn wait_for_selector_impl(
    &self,
    selector: &str,
    options: crate::options::WaitOptions,
  ) -> Result<Option<ElementHandle>> {
    use crate::options::WaitState;
    self.ensure_live()?;
    let below = self.below(selector).await?;
    let gone_is_an_answer = matches!(options.state, Some(WaitState::Hidden | WaitState::Detached));
    let state = options.state.unwrap_or_default();
    let waited = below.frame.wait_for_located(&below, options);
    let outcome = if gone_is_an_answer {
      waited.await
    } else {
      tokio::select! {
        outcome = waited => outcome,
        error = self.left_the_document() => Err(FerriError::invalid_state(format!(
          "{error}\nCall log:\n  - {} to be {state}",
          crate::locator::waiting_for(selector)
        ))),
      }
    };
    self.temp_untag().await;
    outcome
  }

  /// Whether what this element holds is hidden with it, where the frame cannot
  /// tell by itself.
  ///
  /// # Errors
  ///
  /// How the element reads, when it does not hold a frame.
  pub(crate) async fn frame_hidden(&self) -> Result<std::result::Result<Option<bool>, String>> {
    let holder = self
      .js_handle
      .evaluate_serialized("el => window.__fd.frameHolder(el)", empty_arg(), Some(true))
      .await?
      .to_json_like()
      .unwrap_or_default();
    if let Some(preview) = holder["preview"].as_str() {
      return Ok(Err(preview.to_owned()));
    }
    Ok(Ok(holder["hidden"].as_bool()))
  }

  /// Ends once this element is no longer in its document.
  async fn left_the_document(&self) -> FerriError {
    loop {
      crate::abort::sleep(std::time::Duration::from_millis(100)).await;
      let there = self
        .js_handle
        .evaluate_serialized("el => el.isConnected", empty_arg(), Some(true))
        .await;
      match there {
        Ok(SerializedValue::Bool(true)) => {},
        Ok(_) => return crate::locator::not_attached(),
        // A browser on its way out takes the documents first.
        Err(_) => {
          crate::abort::sleep(std::time::Duration::from_millis(100)).await;
          return if self.page().is_closed() {
            FerriError::target_closed(None)
          } else {
            crate::locator::not_attached()
          };
        },
      }
    }
  }

  /// A locator of what `selector` matches below this element, which goes into frames.
  /// [`Self::temp_untag`] has to follow.
  async fn below(&self, selector: &str) -> Result<crate::Locator> {
    self.page().inner().shared().selectors().parts_json(selector)?;
    let strict = self.page().main_frame().selector_locator(selector, None).is_strict();
    Ok(self.tagged().await?.locator(selector).finding_hidden().strict(strict))
  }

  // ── Temp-tag bridge to Locator actions ───────────────────────────────

  /// Mark this element with an attribute of its own and answer with a
  /// locator of it, so that every action goes through [`crate::Locator`]'s
  /// retries and actionability checks. [`Self::temp_untag`] takes the
  /// attribute away.
  pub(super) async fn tagged(&self) -> Result<crate::Locator> {
    let nonce = TAG_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tag = format!(
      "node => {{ const el = node.nodeType === 1 ? node : node.parentElement; \
         if (!el) throw new Error('Node is not an element'); \
         el.setAttribute('data-fd-eh', 'fdeh{nonce:x}'); \
         const view = el.ownerDocument.defaultView; return !view || view === view.top; }}"
    );
    let on_top = self
      .js_handle
      .evaluate_serialized(&tag, SerializedArgument::default(), Some(true))
      .await?;
    let selector = format!("[data-fd-eh='fdeh{nonce:x}']");
    let find_in = |frame: &crate::frame::Frame| frame.locator(&selector).finding_hidden().pinned();
    if !matches!(on_top, SerializedValue::Bool(true)) {
      for frame in self.page().frames().iter().filter(|frame| !frame.is_main_frame()) {
        let locator = find_in(frame);
        if locator.count().await.is_ok_and(|found| found > 0) {
          return Ok(locator);
        }
      }
    }
    Ok(find_in(&self.page().main_frame()))
  }

  /// Best-effort untag. Elements detached during the action can't be
  /// untagged; we swallow the error so the action's own error path
  /// is what the caller sees.
  pub(super) async fn temp_untag(&self) {
    let _ = self
      .js_handle
      .evaluate_serialized(
        "node => { const el = node.nodeType === 1 ? node : node.parentElement; if (el) el.removeAttribute('data-fd-eh'); }",
        SerializedArgument::default(),
        Some(true),
      )
      .await;
  }
}

impl std::fmt::Debug for ElementHandle {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("ElementHandle")
      .field("remote", self.remote())
      .field("disposed", &self.is_disposed())
      .finish()
  }
}

mod actions;
