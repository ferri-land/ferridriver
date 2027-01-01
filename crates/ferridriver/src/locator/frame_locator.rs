//! `FrameLocator`, Playwright-parity selector builders, and cross-iframe `ariaSnapshot` stitching.

use std::fmt::Write as _;

use crate::error::Result;
use crate::options::{RoleOptions, StringOrRegex, TextOptions};
use crate::selectors;

use super::frame_resolve::{ANY_FRAME_NTH, NO_NTH_FRAME};
use super::{ANY_FRAME, Locator};

// ── FrameLocator ──────────────────────────────────────────────────────────────

/// A selector-builder that produces parent-frame [`Locator`]s targeting
/// content inside an `<iframe>`. Mirrors Playwright's `FrameLocator`
/// exactly:
///
/// `/tmp/playwright/packages/playwright-core/src/client/locator.ts::FrameLocatorImpl`
///
/// Holds the parent [`crate::Frame`] (the one whose document contains the
/// `<iframe>` element) and the iframe's CSS-selector chain. Every
/// builder method composes a Locator selector with
/// `>> internal:control=enter-frame >>` so the iframe traversal is
/// performed by the selector engine at action time — not eagerly at
/// construction. The resulting `Locator` is the same `Locator` type
/// used everywhere else (no separate iframe-aware locator).
///
/// All methods are synchronous; `internal:control=enter-frame` is the
/// engine-side directive that switches root from the iframe element to
/// its `contentDocument` when a subsequent selector part runs.
#[derive(Clone)]
pub struct FrameLocator {
  /// Parent frame whose document contains the `<iframe>` element.
  /// For top-level `page.frame_locator(sel)` this is the main frame;
  /// nested `frame_locator.frame_locator(sel)` keeps the same parent
  /// frame and just appends to the selector chain.
  frame: crate::frame::Frame,
  /// CSS-selector chain ending at the `<iframe>` element. Composed with
  /// `>> internal:control=enter-frame >>` whenever we step further in.
  frame_selector: String,
}

impl FrameLocator {
  /// Construct a `FrameLocator` for an `<iframe>` matched by
  /// `iframe_selector` inside `parent_frame`'s document. Sync.
  #[must_use]
  pub fn for_iframe_in(parent_frame: crate::frame::Frame, iframe_selector: String) -> Self {
    Self {
      frame: parent_frame,
      frame_selector: iframe_selector,
    }
  }

  fn enter(&self, selector: &str) -> String {
    if self.frame_selector == ANY_FRAME {
      return format!("{ANY_FRAME} >> {selector}");
    }
    format!("{} >> internal:control=enter-frame >> {selector}", self.frame_selector)
  }

  /// Playwright: `frameLocator.locator(selectorOrLocator: string | Locator,
  /// options?: LocatorOptions): Locator` — sync, bound to the parent
  /// frame with an `enter-frame` selector chain. A locator is entered by
  /// its own selector; one from another page cannot match, which the
  /// selector engine reports when the locator is used. The options-bag
  /// form is [`Self::locator_with`].
  #[must_use]
  pub fn locator(&self, selector_or_locator: impl Into<crate::options::LocatorLike>) -> Locator {
    match selector_or_locator.into() {
      crate::options::LocatorLike::Selector(selector) => self.child(&selector),
      crate::options::LocatorLike::Locator(inner) if self.frame.page() == inner.frame.page() => {
        self.child(&inner.selector)
      },
      crate::options::LocatorLike::Locator(_) => self.child("internal:cross-frame-error=true"),
    }
  }

  /// [`Self::locator`] with Playwright's `LocatorOptions` filter bag.
  #[must_use]
  pub fn locator_with(
    &self,
    selector_or_locator: impl Into<crate::options::LocatorLike>,
    options: &crate::options::FilterOptions,
  ) -> Locator {
    self.locator(selector_or_locator).filter_with(options)
  }

  fn child(&self, selector: &str) -> Locator {
    Locator::new(self.frame.clone(), self.enter(selector))
  }

  /// `getByRole` inside this iframe.
  #[must_use]
  pub fn get_by_role(
    &self,
    role: impl Into<crate::options::Role>,
  ) -> crate::locator_builder::LocatorBuilder<RoleOptions> {
    let fl = self.clone();
    let role = role.into();
    crate::locator_builder::LocatorBuilder::new(move |opts| fl.child(&build_role_selector(role.as_str(), opts)))
  }

  /// `getByText` inside this iframe.
  #[must_use]
  pub fn get_by_text(&self, text: impl Into<StringOrRegex>) -> crate::locator_builder::LocatorBuilder<TextOptions> {
    self.text_like_builder("internal:text", text.into())
  }

  /// `getByTestId` inside this iframe.
  #[must_use]
  pub fn get_by_test_id(&self, test_id: impl Into<StringOrRegex>) -> Locator {
    self.child(&build_testid_selector(&self.frame.test_id_attribute(), &test_id.into()))
  }

  /// `getByLabel` inside this iframe.
  #[must_use]
  pub fn get_by_label(&self, text: impl Into<StringOrRegex>) -> crate::locator_builder::LocatorBuilder<TextOptions> {
    self.text_like_builder("internal:label", text.into())
  }

  /// `getByPlaceholder` inside this iframe.
  #[must_use]
  pub fn get_by_placeholder(
    &self,
    text: impl Into<StringOrRegex>,
  ) -> crate::locator_builder::LocatorBuilder<TextOptions> {
    self.attr_builder("placeholder", text.into())
  }

  /// `getByAltText` inside this iframe.
  #[must_use]
  pub fn get_by_alt_text(&self, text: impl Into<StringOrRegex>) -> crate::locator_builder::LocatorBuilder<TextOptions> {
    self.attr_builder("alt", text.into())
  }

  /// `getByTitle` inside this iframe.
  #[must_use]
  pub fn get_by_title(&self, text: impl Into<StringOrRegex>) -> crate::locator_builder::LocatorBuilder<TextOptions> {
    self.attr_builder("title", text.into())
  }

  fn text_like_builder(
    &self,
    kind: &'static str,
    text: StringOrRegex,
  ) -> crate::locator_builder::LocatorBuilder<TextOptions> {
    let fl = self.clone();
    crate::locator_builder::LocatorBuilder::new(move |opts| fl.child(&build_text_like_selector(kind, &text, opts)))
  }

  fn attr_builder(
    &self,
    attr: &'static str,
    text: StringOrRegex,
  ) -> crate::locator_builder::LocatorBuilder<TextOptions> {
    let fl = self.clone();
    crate::locator_builder::LocatorBuilder::new(move |opts| fl.child(&build_attr_selector(attr, &text, opts)))
  }

  /// The locator pointing at the `<iframe>` element itself, in the
  /// parent frame's context. Mirrors Playwright's `frameLocator.owner()`.
  #[must_use]
  pub fn owner(&self) -> Locator {
    Locator::new(self.frame.clone(), self.frame_selector.clone())
  }

  /// `frameLocator` for a nested `<iframe>`. Mirrors Playwright's
  /// `frameLocator.frameLocator(selector)` — appends an enter-frame
  /// step plus the next iframe selector.
  #[must_use]
  pub fn frame_locator(&self, selector: impl AsRef<str>) -> FrameLocator {
    let selector = selector.as_ref();
    FrameLocator {
      frame: self.frame.clone(),
      frame_selector: self.enter(selector),
    }
  }

  /// First matching iframe (`nth=0`). A `frameLocator()` that names no iframe
  /// has none to pick from: what is located in it fails when used.
  #[must_use]
  pub fn first(&self) -> FrameLocator {
    self.nth(0)
  }

  /// Last matching iframe (`nth=-1`), as [`Self::first`].
  #[must_use]
  pub fn last(&self) -> FrameLocator {
    self.nth(-1)
  }

  /// Nth matching iframe, as [`Self::first`].
  #[must_use]
  pub fn nth(&self, index: i32) -> FrameLocator {
    FrameLocator {
      frame: self.frame.clone(),
      frame_selector: if self.frame_selector == ANY_FRAME {
        format!("{ANY_FRAME_NTH}={index}")
      } else {
        format!("{} >> nth={index}", self.frame_selector)
      },
    }
  }

  /// [`Self::nth`], failing here rather than when used, as Playwright's
  /// throws.
  ///
  /// # Errors
  ///
  /// [`crate::error::FerriError::InvalidArgument`] on `frameLocator()`,
  /// which names no iframe to pick from.
  pub fn try_nth(&self, index: i32) -> Result<FrameLocator> {
    if self.frame_selector == ANY_FRAME {
      return Err(crate::error::FerriError::invalid_argument("frameLocator", NO_NTH_FRAME));
    }
    Ok(self.nth(index))
  }
}

impl std::fmt::Debug for FrameLocator {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("FrameLocator")
      .field("frame_selector", &self.frame_selector)
      .field("frame", &self.frame)
      .finish()
  }
}

// ── Selector builders ───────────────────────────────────────────────────────

/// Compute the drag press/release point from an element's bounding rect and
/// an optional `position`. When `position` is `Some`, the point is the
/// element's padding-box top-left offset by `(position.x, position.y)` —
/// matching Playwright's `sourcePosition` / `targetPosition` semantics. When
/// `position` is `None`, the element's center is used.
/// Page-side body for [`Locator::drop`]. Runs with `this` bound to the
/// target element and a JSON-literal `arg` ({payloads, data, modifiers,
/// position}) in scope. Mirrors Playwright's `dom.ts::_drop` page-side
/// closure: builds a `DataTransfer`, adds the `File` objects + `setData`
/// entries, then dispatches `dragenter` / `dragover` / `drop`. Returns a
/// status string the Rust side maps to `Ok`/`Err`.
pub(super) const DROP_BODY: &str = r"
  if (!this.isConnected || this.nodeType !== 1) return 'error:notconnected';
  this.scrollIntoViewIfNeeded ? this.scrollIntoViewIfNeeded() : this.scrollIntoView();
  const r = this.getBoundingClientRect();
  const point = arg.position
    ? { x: r.x + arg.position.x, y: r.y + arg.position.y }
    : { x: r.x + r.width / 2, y: r.y + r.height / 2 };
  const dt = new DataTransfer();
  for (const p of arg.payloads) {
    const bin = atob(p.buffer);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    dt.items.add(new File([bytes], p.name, { type: p.mimeType }));
  }
  for (const entry of arg.data) dt.setData(entry.mimeType, entry.value);
  const makeEvent = (type) => new DragEvent(type, {
    bubbles: true,
    cancelable: true,
    composed: true,
    clientX: point.x,
    clientY: point.y,
    altKey: arg.modifiers.alt,
    ctrlKey: arg.modifiers.ctrl,
    metaKey: arg.modifiers.meta,
    shiftKey: arg.modifiers.shift,
    dataTransfer: dt,
  });
  this.dispatchEvent(makeEvent('dragenter'));
  const over = makeEvent('dragover');
  this.dispatchEvent(over);
  if (!over.defaultPrevented) {
    this.dispatchEvent(makeEvent('dragleave'));
    return 'not-accepted';
  }
  this.dispatchEvent(makeEvent('drop'));
  return 'accepted';
";

/// Playwright's `injectedScript.ts::setInputFiles`, with `this` as the
/// node and `payloads` in scope: the files a script names become the
/// input's `FileList`, and the page hears `input` then `change`.
pub(super) const SET_INPUT_FILES_BODY: &str = "
  if (this.nodeType !== Node.ELEMENT_NODE)
    throw new Error('Node is not of type HTMLElement');
  if (this.nodeName !== 'INPUT')
    throw new Error('Not an <input> element');
  if ((this.getAttribute('type') || '').toLowerCase() !== 'file')
    throw new Error('Not an input[type=file] element');
  const transfer = new DataTransfer();
  for (const file of payloads) {
    const bytes = Uint8Array.from(atob(file.buffer), c => c.charCodeAt(0));
    transfer.items.add(new File([bytes], file.name, { type: file.mimeType }));
  }
  this.files = transfer.files;
  this.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
  this.dispatchEvent(new Event('change', { bubbles: true }));
";

/// Lower files into the page-side `{name, mimeType, buffer(base64)}`
/// records that [`DROP_BODY`] and [`SET_INPUT_FILES_BODY`] rebuild into
/// `File` objects. Disk paths are read into buffers (matching
/// Playwright's co-located server path); in-memory payloads carry their
/// bytes already.
pub(super) fn lower_drop_files(files: Option<crate::options::InputFiles>) -> Result<Vec<serde_json::Value>> {
  use base64::Engine as _;
  match files {
    Some(crate::options::InputFiles::Paths(paths)) => {
      let mut out = Vec::with_capacity(paths.len());
      for p in paths {
        let bytes = std::fs::read(&p)
          .map_err(|e| crate::error::FerriError::io(format!("failed to read file {}", p.display()), e))?;
        let name = p.file_name().map_or_default(|n| n.to_string_lossy().into_owned());
        out.push(serde_json::json!({
          "name": name,
          "mimeType": guess_mime_type(&name),
          "buffer": base64::engine::general_purpose::STANDARD.encode(&bytes),
        }));
      }
      Ok(out)
    },
    Some(crate::options::InputFiles::Payloads(payloads)) => Ok(
      payloads
        .into_iter()
        .map(|p| {
          let mime = if p.mime_type.is_empty() {
            "application/octet-stream".to_string()
          } else {
            p.mime_type
          };
          serde_json::json!({
            "name": p.name,
            "mimeType": mime,
            "buffer": base64::engine::general_purpose::STANDARD.encode(&p.buffer),
          })
        })
        .collect(),
    ),
    None => Ok(Vec::new()),
  }
}

/// Best-effort MIME type for a filename based on its extension. Used by
/// [`Locator::drop`] when reading `DropPayload` file paths from disk and by
/// `route.fulfill({ path })`, neither of which is given an explicit MIME
/// type. Falls back to `application/octet-stream` for unknown extensions.
#[must_use]
pub fn guess_mime_type(name: &str) -> &'static str {
  let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
  match ext.as_str() {
    "txt" | "text" => "text/plain",
    "html" | "htm" => "text/html",
    "css" => "text/css",
    "csv" => "text/csv",
    "js" | "mjs" => "text/javascript",
    "json" => "application/json",
    "xml" => "application/xml",
    "pdf" => "application/pdf",
    "png" => "image/png",
    "jpg" | "jpeg" => "image/jpeg",
    "gif" => "image/gif",
    "svg" => "image/svg+xml",
    "webp" => "image/webp",
    "zip" => "application/zip",
    _ => "application/octet-stream",
  }
}

pub(crate) fn build_role_selector(role: &str, opts: &RoleOptions) -> String {
  let mut sel = format!("internal:role={role}");
  if let Some(name) = &opts.name {
    let escaped = escape_for_attribute_selector(name, opts.exact == Some(true));
    let _ = write!(sel, "[name={escaped}]");
  }
  if let Some(description) = &opts.description {
    let escaped = escape_for_attribute_selector(description, opts.exact == Some(true));
    let _ = write!(sel, "[description={escaped}]");
  }
  if let Some(checked) = opts.checked {
    let _ = write!(sel, "[checked={checked}]");
  }
  if let Some(disabled) = opts.disabled {
    let _ = write!(sel, "[disabled={disabled}]");
  }
  if let Some(expanded) = opts.expanded {
    let _ = write!(sel, "[expanded={expanded}]");
  }
  if let Some(level) = opts.level {
    let _ = write!(sel, "[level={level}]");
  }
  if let Some(pressed) = opts.pressed {
    let _ = write!(sel, "[pressed={pressed}]");
  }
  if let Some(selected) = opts.selected {
    let _ = write!(sel, "[selected={selected}]");
  }
  if let Some(include_hidden) = opts.include_hidden {
    let _ = write!(sel, "[include-hidden={include_hidden}]");
  }
  sel
}

/// Build a Playwright-native text-engine selector body. `engine_prefix`
/// is one of `internal:text` / `internal:label`. For `text: String` we
/// emit `"quoted"i` / `"quoted"s`; for `text: Regex` we emit
/// `/source/flags`. Mirrors
/// `packages/isomorphic/stringUtils.ts::escapeForTextSelector` from
/// `/tmp/playwright`.
pub(crate) fn build_text_like_selector(engine_prefix: &str, text: &StringOrRegex, opts: &TextOptions) -> String {
  let body = escape_for_text_selector(text, opts.exact == Some(true));
  format!("{engine_prefix}={body}")
}

/// Build a Playwright-native attribute-engine selector body of the
/// form `internal:attr=[<name>=<escaped>]` for `get_by_alt_text`,
/// `get_by_title`, `get_by_placeholder`. Mirrors
/// `packages/isomorphic/locatorUtils.ts::getByAttributeTextSelector`.
pub(crate) fn build_attr_selector(attr: &str, value: &StringOrRegex, opts: &TextOptions) -> String {
  let escaped = escape_for_attribute_selector(value, opts.exact == Some(true));
  format!("internal:attr=[{attr}={escaped}]")
}

/// Build a `get_by_test_id` selector. Testid matches are always exact
/// per Playwright.
pub(crate) fn build_testid_selector(attr_name: &str, testid: &StringOrRegex) -> String {
  let escaped = escape_for_attribute_selector(testid, true);
  // Playwright's `encodeTestIdAttributeName`
  // (`packages/isomorphic/locatorUtils.ts`): the comma form names more
  // than one attribute, and the list has to survive the attribute-
  // selector parser as ONE name, so it is JSON-quoted.
  if attr_name.contains(',') {
    let quoted = serde_json::Value::String(attr_name.to_string()).to_string();
    return format!("internal:testid=[{quoted}={escaped}]");
  }
  format!("internal:testid=[{attr_name}={escaped}]")
}

/// Port of Playwright's `escapeForTextSelector` from
/// `/tmp/playwright/packages/isomorphic/stringUtils.ts`.
///
/// For a literal string returns `"quoted"i` (substring,
/// case-insensitive) or `"quoted"s` (exact, case-sensitive). For a
/// regex returns the `/source/flags` literal form with `>>` escaped so
/// the selector chain operator doesn't collide. `unicode`/`unicodeSets`
/// regex flags are preserved — the injected engine's `RegExp`
/// construction handles them natively.
pub(super) fn escape_for_text_selector(value: &StringOrRegex, exact: bool) -> String {
  match value {
    StringOrRegex::String(s) => {
      let quoted = serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""));
      format!("{quoted}{}", if exact { "s" } else { "i" })
    },
    StringOrRegex::Regex { source, flags } => escape_regex_for_selector(source, flags),
  }
}

/// Port of Playwright's `escapeForAttributeSelector`.
fn escape_for_attribute_selector(value: &StringOrRegex, exact: bool) -> String {
  match value {
    StringOrRegex::String(s) => {
      let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
      format!("\"{escaped}\"{}", if exact { "s" } else { "i" })
    },
    StringOrRegex::Regex { source, flags } => escape_regex_for_selector(source, flags),
  }
}

/// Port of Playwright's `escapeRegexForSelector`
/// (`injected/isomorphic/stringUtils.ts`). For regexes with `unicode` /
/// `unicodeSets` flags the literal goes out verbatim (identity escapes
/// are not allowed in those modes). Otherwise a quote that is not
/// already escaped gets a backslash, so a regex inside an attribute
/// clause (`internal:role=link[name=/Salama's/]`) does not end the value
/// at its `'`, and `>>` is escaped so the chain operator does not split
/// the literal.
fn escape_regex_for_selector(source: &str, flags: &str) -> String {
  let literal = format!("/{source}/{flags}");
  if flags.contains('u') || flags.contains('v') {
    return literal;
  }
  let mut escaped = String::with_capacity(literal.len() + 4);
  let mut backslashes = 0usize;
  for c in literal.chars() {
    if matches!(c, '"' | '\'' | '`') && backslashes.is_multiple_of(2) {
      escaped.push('\\');
    }
    backslashes = if c == '\\' { backslashes + 1 } else { 0 };
    escaped.push(c);
  }
  escaped.replace(">>", "\\>\\>")
}

/// Produce the Playwright-compatible JSON-quoted form of an inner
/// selector string — matches the output of `JSON.stringify(str)` in JS.
/// Used by [`Locator::filter`] and [`Locator::and`] / [`Locator::or`]
/// when embedding nested selector text in `internal:*` clauses.
///
/// Falls back to a Rust `{:?}` debug form if `serde_json` cannot encode
/// (impossible for valid UTF-8 strings, but kept for defensive symmetry
/// with existing call sites at `and` / `or`).
pub(super) fn json_quote(s: &str) -> String {
  serde_json::to_string(s).unwrap_or_else(|_| format!("{s:?}"))
}

// ── ariaSnapshot cross-iframe stitching ─────────────────────────────────────
//
// Mirrors Playwright's server `ariaSnapshotJSONForFrame`
// (`packages/playwright-core/src/server/page.ts`). The injected
// `ariaSnapshotFrame` builds one frame's tree and reports the `<iframe>`
// nodes it gave refs to (`iframeRefs` / `iframeDepths`); the host resolves
// each into its child browsing context and sets the child's tree as the
// `iframe` node's children.

/// What a snapshot of a page comes to.
pub(super) enum AriaTree {
  Merged(Vec<serde_json::Value>),
  /// The one tree there is, rendered where it was built.
  Yaml(String),
}

/// Decoded result of `window.__fd.ariaSnapshotFrame`.
#[derive(serde::Deserialize, Default)]
pub(super) struct AriaRaw {
  /// The rendered tree, where it was asked for and no other goes into it.
  #[serde(default)]
  pub(super) yaml: Option<String>,
  #[serde(default)]
  json: Vec<serde_json::Value>,
  /// May contain `null` entries — `mode: 'default'` assigns no refs, so
  /// the renderer pushes `undefined` for un-reffed iframes (filtered out
  /// exactly like Playwright's `ref in iframeDepths` check).
  #[serde(default, rename = "iframeRefs")]
  iframe_refs: Vec<Option<String>>,
  #[serde(default, rename = "iframeDepths")]
  iframe_depths: rustc_hash::FxHashMap<String, i32>,
  #[serde(default, rename = "baseURI")]
  base_uri: String,
  #[serde(default, rename = "lastRef")]
  pub(super) last_ref: u32,
}

/// A child frame's merged tree, and what its links are relative to.
struct AriaChild {
  json: Vec<serde_json::Value>,
  base_uri: String,
}

/// Where `frame`'s content starts in the main frame's viewport, as the
/// JavaScript point its boxes are shifted by.
pub(super) async fn aria_frame_offset(frame: &crate::frame::Frame, boxes: Option<bool>) -> Result<serde_json::Value> {
  let origin = || serde_json::json!({ "x": 0, "y": 0 });
  if boxes != Some(true) || frame.is_main_frame() {
    return Ok(origin());
  }
  let owner = frame.frame_element().await?;
  let Some(bounds) = owner.bounding_box().await? else {
    return Ok(origin());
  };
  let inset = owner
    .as_js_handle()
    .evaluate_serialized(
      "iframe => window.__fd.iframeContentOffset(iframe)",
      crate::protocol::SerializedArgument::default(),
      Some(true),
    )
    .await?;
  let inset = |axis: usize| {
    inset
      .as_array()
      .and_then(|sides| sides.get(axis)?.as_number())
      .unwrap_or(0.0)
  };
  Ok(serde_json::json!({ "x": bounds.x + inset(0), "y": bounds.y + inset(1) }))
}

/// Build the options of the injected call. `seq` numbers the frame, which the
/// injected script, being one for all of a page's frames, cannot know.
pub(super) fn aria_opts_json(
  mode: &str,
  depth: Option<i32>,
  boxes: Option<bool>,
  frame: &crate::frame::Frame,
  yaml: bool,
) -> String {
  let mut options = serde_json::json!({ "mode": mode, "seq": frame.seq(), "yaml": yaml });
  if let Some(depth) = depth {
    options["depth"] = depth.into();
  }
  if boxes == Some(true) {
    options["boxes"] = true.into();
  }
  options.to_string()
}

pub(super) fn parse_aria_raw(s: &str) -> Result<AriaRaw> {
  if s.trim().is_empty() {
    return Ok(AriaRaw::default());
  }
  serde_json::from_str(s).map_err(|e| crate::error::FerriError::evaluation(format!("ariaSnapshot parse: {e}")))
}

/// `frame`'s tree (already built into `raw`) with every rendered child
/// iframe's tree merged under its `iframe` node. Boxed so the
/// frame -> child-frame recursion has a finite future size.
pub(super) fn aria_merge_frame(
  frame: crate::frame::Frame,
  raw: AriaRaw,
  mode: String,
  depth: Option<i32>,
  boxes: Option<bool>,
) -> futures::future::BoxFuture<'static, Result<Vec<serde_json::Value>>> {
  Box::pin(async move {
    // Playwright: `iframeRefs.filter(ref => ref in iframeDepths)`.
    let rendered: Vec<String> = raw
      .iframe_refs
      .iter()
      .flatten()
      .filter(|r| raw.iframe_depths.contains_key(*r))
      .cloned()
      .collect();
    let mut children = rustc_hash::FxHashMap::with_capacity_and_hasher(rendered.len(), rustc_hash::FxBuildHasher);
    for refv in &rendered {
      // One that cannot be read stays a bare `iframe`, as in Playwright.
      let child = aria_child_snapshot(&frame, refv, &mode, depth, boxes, &raw.iframe_depths).await;
      if let Ok(Some(child)) = child {
        children.insert(refv.clone(), child);
      }
    }
    let mut json = raw.json;
    for node in &mut json {
      merge_iframe_children(node, &mut children, mode == "ai");
    }
    Ok(json)
  })
}

/// Playwright's `mergeIframeChildren`.
fn merge_iframe_children(
  node: &mut serde_json::Value,
  children: &mut rustc_hash::FxHashMap<String, AriaChild>,
  with_base_uri: bool,
) {
  let Some(object) = node.as_object_mut() else {
    return;
  };
  let own_ref = object.get("ref").and_then(serde_json::Value::as_str).map(str::to_owned);
  if object.get("role").and_then(serde_json::Value::as_str) == Some("iframe")
    && let Some(own_ref) = own_ref
  {
    if let Some(child) = children.remove(&own_ref) {
      if with_base_uri {
        object.insert("baseURI".into(), serde_json::Value::String(child.base_uri));
      }
      if !child.json.is_empty() {
        object.remove("text");
        object.insert("children".into(), serde_json::Value::Array(child.json));
      }
    }
    return;
  }
  if let Some(serde_json::Value::Array(kids)) = object.get_mut("children") {
    for kid in kids {
      merge_iframe_children(kid, children, with_base_uri);
    }
  }
}

/// Render a merged tree as YAML, in `frame`, with the renderer the
/// injected script ships (`renderAriaSnapshotAsYaml`).
pub(super) async fn render_aria_snapshot(frame: &crate::frame::Frame, json: &[serde_json::Value]) -> Result<String> {
  let frame_id = frame.child_id();
  selectors::ensure_aria_support(frame.page().inner(), frame_id.as_deref()).await?;
  let literal =
    serde_json::to_string(&serde_json::to_string(json).map_err(|e| crate::error::FerriError::Json(e.to_string()))?)
      .map_err(|e| crate::error::FerriError::Json(e.to_string()))?;
  let js = format!("() => window.__fd.renderAriaSnapshot(JSON.parse({literal}))");
  let rendered = frame
    .evaluate_serialized(&js, crate::protocol::SerializedArgument::default(), Some(true))
    .await?;
  Ok(rendered.as_str().map_or_default(str::to_owned))
}

/// Resolve one child iframe (`refv`) into its content frame, snapshot
/// its `<body>`, and recurse. A missing element or unresolvable content
/// frame yields none, and the parent keeps its bare `iframe`
/// node, as Playwright's does.
async fn aria_child_snapshot(
  frame: &crate::frame::Frame,
  refv: &str,
  mode: &str,
  depth: Option<i32>,
  boxes: Option<bool>,
  depths: &rustc_hash::FxHashMap<String, i32>,
) -> Result<Option<AriaChild>> {
  let page = frame.page();
  let frame_id = frame.child_id();
  let Ok(iframe_node) =
    selectors::query_one(page.inner(), &format!("aria-ref={refv}"), false, frame_id.as_deref()).await
  else {
    return Ok(None);
  };
  let iframe_handle = crate::element_handle::ElementHandle::from_any_element(page.clone(), iframe_node).await?;
  let Some(child_frame) = iframe_handle.content_frame().await? else {
    return Ok(None);
  };

  // Playwright: `childDepth = options.depth ? depth - iframeDepth - 1
  // : undefined` — `0` is falsy there too, so it maps to "unlimited".
  let iframe_depth = depths.get(refv).copied().unwrap_or(0);
  let child_depth = match depth {
    Some(d) if d != 0 => Some(d - iframe_depth - 1),
    _ => None,
  };

  let copts = aria_opts_json(mode, child_depth, boxes, &child_frame, false);
  let offset = aria_frame_offset(&child_frame, boxes).await?;
  let child_frame_id = child_frame.child_id();
  selectors::ensure_aria_support(child_frame.page().inner(), child_frame_id.as_deref()).await?;
  let body_js = format!(
    "async () => {{
      // `body,frameset,:root:not(html)`, waiting for a document that has none yet.
      const root = () => document.body || document.querySelector(':root:not(html)');
      if (!root()) {{
        await new Promise(resolve => {{
          const observer = new MutationObserver(() => {{
            if (root()) {{ observer.disconnect(); resolve(); }}
          }});
          observer.observe(document, {{ childList: true, subtree: true }});
        }});
      }}
      return JSON.stringify(window.__fd.ariaSnapshotFrame(root(), {copts}, {offset}));
    }}"
  );
  let raw_s = child_frame
    .evaluate_serialized(&body_js, crate::protocol::SerializedArgument::default(), Some(true))
    .await?
    .as_str()
    .map_or_default(std::string::ToString::to_string);
  if raw_s.is_empty() {
    return Ok(None);
  }
  let child_raw = parse_aria_raw(&raw_s)?;
  page.gave_refs(&child_frame, child_raw.last_ref);
  let base_uri = child_raw.base_uri.clone();
  let json = aria_merge_frame(child_frame, child_raw, mode.to_string(), child_depth, boxes).await?;
  Ok(Some(AriaChild { json, base_uri }))
}

#[cfg(test)]
mod test_id_selector_tests {
  use super::build_testid_selector;

  #[test]
  fn a_test_id_selector_names_its_attribute() {
    assert_eq!(
      build_testid_selector("data-testid", &"alpha".into()),
      r#"internal:testid=[data-testid="alpha"s]"#
    );
    assert_eq!(
      build_testid_selector("data-test-id", &"alpha".into()),
      r#"internal:testid=[data-test-id="alpha"s]"#
    );
    // Playwright's `encodeTestIdAttributeName`: the comma form is ONE
    // name to the attribute-selector parser, so it is JSON-quoted.
    assert_eq!(
      build_testid_selector("data-pw,data-ti", &"alpha".into()),
      r#"internal:testid=["data-pw,data-ti"="alpha"s]"#
    );
  }
}

#[cfg(test)]
mod regex_selector_tests {
  use super::escape_regex_for_selector;

  /// Playwright's `escapeRegexForSelector`: an unescaped quote gains a
  /// backslash, an escaped one keeps its own, and `>>` is escaped.
  #[test]
  fn quotes_in_a_regex_are_escaped_for_the_selector() {
    assert_eq!(
      escape_regex_for_selector("Salama's summary", "i"),
      r"/Salama\'s summary/i"
    );
    assert_eq!(escape_regex_for_selector(r#"a"b`c"#, ""), r#"/a\"b\`c/"#);
    assert_eq!(escape_regex_for_selector(r"it\'s", ""), r"/it\'s/");
    assert_eq!(escape_regex_for_selector(r"a\\'b", ""), r"/a\\\'b/");
    assert_eq!(escape_regex_for_selector("a>>b", ""), r"/a\>\>b/");
    assert_eq!(escape_regex_for_selector("it's", "u"), "/it's/u");
  }
}
