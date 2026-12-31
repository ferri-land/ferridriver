//! `LocatorJs`: JS wrapper around `ferridriver::locator::Locator`.

use ferridriver::locator::Locator;
use ferridriver::options::{FilterOptions, LocatorLike};
use ferrijs::js::Opt;

use crate::bindings::convert::FerriResultCtxExt;
use crate::bindings::convert::type_error;

/// Shape of filter options read out of a JS object via prototype-aware
/// property lookup. `has`/`hasNot` may be either a selector string or a
/// `LocatorJs` class instance — we accept both because Playwright's own
/// JS API does (`has: Locator` officially, but users commonly pass
/// plain `{ selector: '...' }` shapes in tests).
pub(crate) struct ParsedLocatorOptions {
  pub has_text: Option<ferridriver::options::StringOrRegex>,
  pub has_not_text: Option<ferridriver::options::StringOrRegex>,
  pub has: Option<LocatorLike>,
  pub has_not: Option<LocatorLike>,
  pub visible: Option<bool>,
}

/// Pull a string value from a JS object property, ignoring missing/null.
fn get_string<'js>(obj: &ferrijs::js::Object<'js>, key: &str) -> ferrijs::js::Result<Option<String>> {
  let v: ferrijs::js::Value<'js> = obj.get(key)?;
  if v.is_undefined() || v.is_null() {
    return Ok(None);
  }
  match v.as_string() {
    Some(s) => Ok(Some(s.to_string()?)),
    None => Err(type_error(obj.ctx(), format!("filter options: {key}: expected string"))),
  }
}

/// Pull a `string | RegExp` text matcher (`hasText` / `hasNotText`) from
/// a JS object property, ignoring missing/null. Real `RegExp` instances
/// resolve through their prototype `source`/`flags` getters.
fn get_text_matcher<'js>(
  obj: &ferrijs::js::Object<'js>,
  key: &str,
) -> ferrijs::js::Result<Option<ferridriver::options::StringOrRegex>> {
  let v: ferrijs::js::Value<'js> = obj.get(key)?;
  if v.is_undefined() || v.is_null() {
    return Ok(None);
  }
  crate::bindings::page::options::string_or_regex_from_js(&v)
    .map(Some)
    .map_err(|_| type_error(obj.ctx(), format!("filter options: {key}: expected string | RegExp")))
}

/// Pull a `LocatorLike` from a JS object property. Accepts either a
/// `LocatorJs` class instance (we read its `inner.selector()` directly
/// and wrap as [`LocatorLike::Locator`] for same-page checks) or any
/// object exposing a string `.selector` property.
fn get_locator_like<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  obj: &ferrijs::js::Object<'js>,
  key: &str,
) -> ferrijs::js::Result<Option<LocatorLike>> {
  let v: ferrijs::js::Value<'js> = obj.get(key)?;
  if v.is_undefined() || v.is_null() {
    return Ok(None);
  }
  // Preferred path: a real `LocatorJs` class instance — gives us the
  // full `ferridriver::Locator` so `FilterOptions::has` can enforce
  // same-page equality in the Rust core.
  if let Ok(class) = ferrijs::js::Class::<LocatorJs>::from_value(&v) {
    let inner = class.borrow();
    return Ok(Some(LocatorLike::Locator(inner.inner.clone())));
  }
  // Fallback: a plain `{ selector: '...' }` object — works but skips
  // the same-page check (no `Page` reference available).
  if let Some(obj) = v.as_object()
    && let Some(sel) = get_string(obj, "selector")?
  {
    return Ok(Some(LocatorLike::Selector(sel)));
  }
  Err(type_error(
    ctx,
    format!("filter options: {key}: expected Locator instance or {{ selector: string }}"),
  ))
}

/// Refuse a locator of another frame than the one it is to narrow, as
/// Playwright does when the locator is made.
pub(crate) fn check_same_frame(
  ctx: &ferrijs::js::Ctx<'_>,
  frame: &ferridriver::Frame,
  filter: &ferridriver::options::FilterOptions,
) -> ferrijs::js::Result<()> {
  for (name, inner) in [("has", &filter.has), ("hasNot", &filter.has_not)] {
    if let Some(LocatorLike::Locator(inner)) = inner
      && inner.frame().id() != frame.id()
    {
      let refused = format!("Inner \"{name}\" locator must belong to the same frame.");
      return Err(crate::bindings::convert::throw_named(ctx, "Error", refused));
    }
  }
  Ok(())
}

/// Parse `Locator.highlight`'s optional `{ style }` bag. `style` is
/// `string | Record<string, string | number>`. A string becomes
/// [`ferridriver::options::HighlightStyle::Css`]; an object becomes
/// `Object` with each value rendered to CSS text (numbers stringified,
/// strings verbatim; other value types skipped). Parsed synchronously so
/// no `!Send` JS value is held across the async `highlight` await.
fn parse_highlight_style(
  options: Opt<ferrijs::js::Value<'_>>,
) -> ferrijs::js::Result<Option<ferridriver::options::HighlightStyle>> {
  let Some(val) = options.0 else {
    return Ok(None);
  };
  let Some(obj) = val.as_object() else {
    return Ok(None);
  };
  let style: ferrijs::js::Value<'_> = obj.get("style")?;
  if style.is_undefined() || style.is_null() {
    return Ok(None);
  }
  if let Some(s) = style.as_string() {
    return Ok(Some(ferridriver::options::HighlightStyle::Css(s.to_string()?)));
  }
  if let Some(map) = style.as_object() {
    let mut entries = Vec::new();
    for key_res in map.keys::<String>() {
      let key = key_res?;
      let v: ferrijs::js::Value<'_> = map.get(&key)?;
      let rendered = if let Some(s) = v.as_string() {
        s.to_string()?
      } else if let Some(n) = v.as_number() {
        // Match `cssObjectToString`'s template-literal: integers print
        // without a trailing `.0`.
        if n.fract() == 0.0 && n.is_finite() {
          format!("{}", crate::bindings::convert::f64_to_i64(n))
        } else {
          n.to_string()
        }
      } else {
        continue;
      };
      entries.push((key, rendered));
    }
    return Ok(Some(ferridriver::options::HighlightStyle::Object(entries)));
  }
  Ok(None)
}

fn get_bool<'js>(obj: &ferrijs::js::Object<'js>, key: &str) -> ferrijs::js::Result<Option<bool>> {
  let v: ferrijs::js::Value<'js> = obj.get(key)?;
  if v.is_undefined() || v.is_null() {
    return Ok(None);
  }
  v.as_bool()
    .map(Some)
    .ok_or_else(|| type_error(obj.ctx(), format!("filter options: {key}: expected boolean")))
}

/// `ariaSnapshot`'s `TimeoutOptions & { mode?, depth?, boxes? }`, shared
/// by the locator and page forms.
pub(crate) fn aria_snapshot_options<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
) -> ferrijs::js::Result<ferridriver::options::AriaSnapshotOptions> {
  #[derive(serde::Deserialize, Default)]
  #[serde(rename_all = "camelCase", default)]
  struct JsAria {
    mode: Option<String>,
    depth: Option<i32>,
    boxes: Option<bool>,
    timeout: Option<u64>,
  }
  match options.0 {
    Some(v) if !v.is_undefined() && !v.is_null() => {
      let p: JsAria = crate::bindings::convert::serde_from_js(ctx, v)?;
      Ok(ferridriver::options::AriaSnapshotOptions {
        mode: Some(ferridriver::options::AriaSnapshotMode::from_opt_str(p.mode.as_deref())),
        depth: p.depth,
        boxes: p.boxes,
        timeout: p.timeout,
      })
    },
    _ => Ok(ferridriver::options::AriaSnapshotOptions::default()),
  }
}

/// `selectorOrLocator, options?` as `Locator.locator` and
/// `FrameLocator.locator` take them: a real `Locator` (so the core can
/// check it belongs to the same page), or a selector string or
/// `{ selector }`, plus the filter bag when it filters anything.
pub(crate) fn lower_locator_args<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  selector_or_locator: &ferrijs::js::Value<'js>,
  options: Opt<ferrijs::js::Value<'js>>,
  allow_visible: bool,
) -> ferrijs::js::Result<(
  ferridriver::options::LocatorLike,
  Option<ferridriver::options::FilterOptions>,
)> {
  let expected = || type_error(ctx, "locator: expected a selector string or Locator instance");
  let like = if let Some(s) = selector_or_locator.as_string() {
    ferridriver::options::LocatorLike::Selector(s.to_string()?)
  } else if let Ok(class) = ferrijs::js::Class::<LocatorJs>::from_value(selector_or_locator) {
    ferridriver::options::LocatorLike::Locator(class.borrow().inner.clone())
  } else if let Some(obj) = selector_or_locator.as_object() {
    ferridriver::options::LocatorLike::Selector(get_string(obj, "selector")?.ok_or_else(expected)?)
  } else {
    return Err(expected());
  };
  let opts = parse_locator_options_public(ctx, options, allow_visible)?;
  let filter = ferridriver::options::FilterOptions {
    has_text: opts.has_text,
    has_not_text: opts.has_not_text,
    has: opts.has,
    has_not: opts.has_not,
    visible: opts.visible,
  };
  Ok((like, (!is_empty_filter(&filter)).then_some(filter)))
}

pub(crate) fn parse_locator_options_public<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  value: Opt<ferrijs::js::Value<'js>>,
  allow_visible: bool,
) -> ferrijs::js::Result<ParsedLocatorOptions> {
  let Some(val) = value.0 else {
    return Ok(ParsedLocatorOptions {
      has_text: None,
      has_not_text: None,
      has: None,
      has_not: None,
      visible: None,
    });
  };
  if val.is_undefined() || val.is_null() {
    return Ok(ParsedLocatorOptions {
      has_text: None,
      has_not_text: None,
      has: None,
      has_not: None,
      visible: None,
    });
  }
  let obj = val
    .as_object()
    .ok_or_else(|| type_error(ctx, "locator options: expected an options object"))?;
  Ok(ParsedLocatorOptions {
    has_text: get_text_matcher(obj, "hasText")?,
    has_not_text: get_text_matcher(obj, "hasNotText")?,
    has: get_locator_like(ctx, obj, "has")?,
    has_not: get_locator_like(ctx, obj, "hasNot")?,
    visible: if allow_visible { get_bool(obj, "visible")? } else { None },
  })
}

/// Whether `opts` has no fields set — used by bindings to skip the
/// redundant `Some(default)` case before forwarding to Rust core's
/// `locator(sel, Option<FilterOptions>)`.
pub(crate) fn is_empty_filter(opts: &FilterOptions) -> bool {
  opts.has_text.is_none()
    && opts.has_not_text.is_none()
    && opts.has.is_none()
    && opts.has_not.is_none()
    && opts.visible.is_none()
}

#[ferrijs::class(rename = "Locator")]
pub struct LocatorJs {
  inner: Locator,
}

impl LocatorJs {
  #[must_use]
  pub fn new(inner: Locator) -> Self {
    Self { inner }
  }

  /// Read-only access to the wrapped core `Locator` for cross-binding
  /// consumers (e.g. the `expect()` binding lifting a `LocatorJs` into
  /// an assertion target).
  #[must_use]
  pub fn inner_ref(&self) -> &Locator {
    &self.inner
  }
}

crate::bindings::macros::qjs_impl! {
  impl LocatorJs {
    @mixin locator_queries(required_frame_locator);
    @mixin element_actions();
    @mixin content_reading();

    /// The resolved selector string for this locator. Mirrors the NAPI
    /// `Locator.selector` getter; used by `{ selector }`-style locator
    /// round-tripping and by `normalize()` callers reading the canonical form.
    #[js(get, rename = "selector")]
    #[must_use]
    pub fn selector(&self) -> String {
      self.inner.selector().to_string()
    }

    /// Whether this locator is in strict mode (mirrors NAPI `isStrict`).
    #[js(get, rename = "isStrict")]
    #[must_use]
    pub fn is_strict(&self) -> bool {
      self.inner.is_strict()
    }

    /// Returns a copy of this locator with strict-mode toggled.
    #[js(rename = "setStrict")]
    #[must_use]
    pub fn set_strict(&self, strict: bool) -> LocatorJs {
      LocatorJs::new(self.inner.strict(strict))
    }

    /// Playwright: `locator.click({ button: 'right' })` shorthand.
    ///
    /// # Errors
    ///
    /// Rejects with the core error under its Playwright name, such as `TimeoutError`, when the click
    /// fails.
    #[js(rename = "rightClick")]
    pub async fn right_click(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'_>,
    ) -> ferrijs::js::Result<()> {
      call_site
        .scope(async move { self.inner.right_click().await.into_js_with(&ctx) })
        .await
    }

    // ── Chain/refine (return new Locator) ─────────────────────────────────────

    /// Narrow this locator's scope.
    ///
    /// # Errors
    ///
    /// Throws a `TypeError` when `selectorOrLocator` is not a selector string, a `Locator` or a
    /// `{ selector }` object, or when `options` is not an object of the documented shape.
    #[js(rename = "locator")]
    pub fn locator<'js>(
      &self,
      ctx: ferrijs::js::Ctx<'js>,
      selector_or_locator: ferrijs::js::Value<'js>,
      options: Opt<ferrijs::js::Value<'js>>,
    ) -> ferrijs::js::Result<LocatorJs> {
      let (like, filter) = lower_locator_args(&ctx, &selector_or_locator, options, false)?;
      let locator = match filter {
        Some(f) => {
          check_same_frame(&ctx, self.inner.frame(), &f)?;
          self.inner.locator_with(like, &f)
        },
        None => self.inner.locator(like),
      };
      Ok(LocatorJs::new(locator))
    }

    /// Playwright: `locator.filter(options?: LocatorOptions): Locator`.
    ///
    /// # Errors
    ///
    /// Throws a `TypeError` when `options` is not an object of the documented shape.
    #[js(rename = "filter")]
    pub fn filter<'js>(
      &self,
      ctx: ferrijs::js::Ctx<'js>,
      options: Opt<ferrijs::js::Value<'js>>,
    ) -> ferrijs::js::Result<LocatorJs> {
      let parsed = parse_locator_options_public(&ctx, options, true)?;
      let opts = FilterOptions {
        has_text: parsed.has_text,
        has_not_text: parsed.has_not_text,
        has: parsed.has,
        has_not: parsed.has_not,
        visible: parsed.visible,
      };
      check_same_frame(&ctx, self.inner.frame(), &opts)?;
      Ok(LocatorJs::new(self.inner.filter_with(&opts)))
    }

    /// Playwright: `locator.and(locator: Locator): Locator`.
    ///
    /// # Errors
    ///
    /// Throws a `TypeError` when `locator` is not a `Locator`.
    #[js(rename = "and")]
    pub fn and<'js>(&self, ctx: ferrijs::js::Ctx<'js>, other: ferrijs::js::Value<'js>) -> ferrijs::js::Result<LocatorJs> {
      let class = ferrijs::js::Class::<LocatorJs>::from_value(&other)
        .map_err(|_| type_error(&ctx, "Locator.and: expected a Locator instance"))?;
      Ok(LocatorJs::new(self.inner.and(&class.borrow().inner)))
    }

    /// Playwright: `locator.or(locator: Locator): Locator`.
    ///
    /// # Errors
    ///
    /// Throws a `TypeError` when `locator` is not a `Locator`.
    #[js(rename = "or")]
    pub fn or<'js>(&self, ctx: ferrijs::js::Ctx<'js>, other: ferrijs::js::Value<'js>) -> ferrijs::js::Result<LocatorJs> {
      let class = ferrijs::js::Class::<LocatorJs>::from_value(&other)
        .map_err(|_| type_error(&ctx, "Locator.or: expected a Locator instance"))?;
      Ok(LocatorJs::new(self.inner.or(&class.borrow().inner)))
    }

    /// Playwright: `locator.elementHandle(): Promise<ElementHandle>`.
    ///
    /// # Errors
    ///
    /// Rejects with the core error under its Playwright name when resolving fails.
    #[js(rename = "elementHandle")]
    pub async fn element_handle(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'_>,
    ) -> ferrijs::js::Result<crate::bindings::element_handle::ElementHandleJs> {
      call_site
        .scope(async move {
          let inner = self.inner.element_handle().await.into_js_with(&ctx)?;
          Ok(crate::bindings::element_handle::ElementHandleJs::new(inner))
        })
        .await
    }

    /// Playwright: `locator.elementHandles(): Promise<ElementHandle[]>`.
    ///
    /// # Errors
    ///
    /// Rejects with the core error under its Playwright name when resolving fails.
    #[js(rename = "elementHandles")]
    pub async fn element_handles(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'_>,
    ) -> ferrijs::js::Result<Vec<crate::bindings::element_handle::ElementHandleJs>> {
      call_site
        .scope(async move {
          let inner = self.inner.element_handles().await.into_js_with(&ctx)?;
          Ok(
            inner
              .into_iter()
              .map(crate::bindings::element_handle::ElementHandleJs::new)
              .collect(),
          )
        })
        .await
    }

    /// Playwright: `locator.contentFrame(): FrameLocator`.
    #[js(rename = "contentFrame")]
    #[must_use]
    pub fn content_frame(&self) -> crate::bindings::frame_locator::FrameLocatorJs {
      crate::bindings::frame_locator::FrameLocatorJs::new(self.inner.content_frame())
    }

    /// Playwright: `locator.page(): Page`.
    ///
    /// # Errors
    ///
    /// Throws when the engine cannot create or restore the `Page` object.
    #[js(rename = "page")]
    pub fn page<'js>(
      &self,
      ctx: ferrijs::js::Ctx<'js>,
    ) -> ferrijs::js::Result<ferrijs::js::Class<'js, crate::bindings::page::PageJs>> {
      crate::bindings::identity::page_object(&ctx, self.inner.page().clone())
    }

    /// Playwright: `locator.describe(description: string): Locator`.
    #[js(rename = "describe")]
    #[must_use]
    pub fn describe(&self, description: String) -> LocatorJs {
      LocatorJs::new(self.inner.describe(&description))
    }

    /// Playwright: `locator.description(): string | null`.
    #[js(rename = "description")]
    #[must_use]
    pub fn description(&self) -> crate::bindings::convert::Null<String> {
      crate::bindings::convert::Null(self.inner.description())
    }

    /// Playwright: `locator.toString(): string`.
    #[js(rename = "toString")]
    #[must_use]
    pub fn to_js_string(&self) -> String {
      self.inner.to_string()
    }

    /// Playwright: `locator.visible(): Locator`.
    #[js(rename = "visible")]
    #[must_use]
    pub fn visible(&self) -> LocatorJs {
      LocatorJs::new(self.inner.visible())
    }

    /// Playwright: `locator.within(locator: Locator): Locator`.
    ///
    /// # Errors
    ///
    /// Throws a `TypeError` when `locator` is not a `Locator`.
    #[js(rename = "within")]
    pub fn within<'js>(&self, ctx: ferrijs::js::Ctx<'js>, scope: ferrijs::js::Value<'js>) -> ferrijs::js::Result<LocatorJs> {
      let class = ferrijs::js::Class::<LocatorJs>::from_value(&scope)
        .map_err(|_| type_error(&ctx, "Locator.within: expected a Locator instance"))?;
      Ok(LocatorJs::new(self.inner.within(&class.borrow().inner)))
    }

    #[js(rename = "first")]
    #[must_use]
    pub fn first(&self) -> LocatorJs {
      LocatorJs::new(self.inner.first())
    }

    #[js(rename = "last")]
    #[must_use]
    pub fn last(&self) -> LocatorJs {
      LocatorJs::new(self.inner.last())
    }

    #[js(rename = "nth")]
    #[must_use]
    pub fn nth(&self, index: i32) -> LocatorJs {
      LocatorJs::new(self.inner.nth(index))
    }

    // ── Interaction ───────────────────────────────────────────────────────────

    /// Playwright's `locator.clear`.
    ///
    /// # Errors
    ///
    /// Rejects with the core error under its Playwright name when clearing fails.
    #[js(rename = "clear")]
    pub async fn clear(&self, call_site: crate::bindings::CallSite, ctx: ferrijs::js::Ctx<'_>) -> ferrijs::js::Result<()> {
      call_site
        .scope(async move { self.inner.clear().await.into_js_with(&ctx) })
        .await
    }

    /// Playwright: `highlight(options?: { style?: string | Record<string, string | number> }): Promise<Disposable>`.
    ///
    /// # Errors
    ///
    /// Rejects with what a getter throws, or the core error on failure.
    #[js(rename = "highlight")]
    pub async fn highlight(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'_>,
      options: Opt<ferrijs::js::Value<'_>>,
    ) -> ferrijs::js::Result<crate::bindings::disposable::DisposableJs> {
      call_site
        .scope(async move {
          let style = parse_highlight_style(options)?;
          let options = ferridriver::options::HighlightOptions { style };
          let disposable = self.inner.highlight().options(options).await.into_js_with(&ctx)?;
          Ok(crate::bindings::disposable::DisposableJs::new(disposable))
        })
        .await
    }

    /// Playwright: `hideHighlight(): Promise<void>`.
    ///
    /// # Errors
    ///
    /// Rejects with the core error when hiding the overlay fails.
    #[js(rename = "hideHighlight")]
    pub async fn hide_highlight(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'_>,
    ) -> ferrijs::js::Result<()> {
      call_site
        .scope(async move { self.inner.hide_highlight().await.into_js_with(&ctx) })
        .await
    }

    /// Playwright's `locator.type`.
    ///
    /// # Errors
    ///
    /// Rejects with a `TypeError` for malformed options, or the core error on failure.
    #[js(rename = "type")]
    pub async fn type_<'js>(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'js>,
      text: String,
      options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
    ) -> ferrijs::js::Result<()> {
      call_site
        .scope(async move {
          let opts = crate::bindings::convert::parse_type_options(&ctx, options)?;
          self.inner.type_text(&text).maybe_options(opts).await.into_js_with(&ctx)
        })
        .await
    }

    /// Playwright's `locator.pressSequentially`.
    ///
    /// # Errors
    ///
    /// Rejects with a `TypeError` for malformed options, or the core error on failure.
    #[js(rename = "pressSequentially")]
    pub async fn press_sequentially<'js>(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'js>,
      text: String,
      options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
    ) -> ferrijs::js::Result<()> {
      call_site
        .scope(async move {
          let opts = crate::bindings::convert::parse_type_options(&ctx, options)?;
          self
            .inner
            .press_sequentially(&text)
            .maybe_options(opts)
            .await
            .into_js_with(&ctx)
        })
        .await
    }

    /// Playwright's `locator.focus`.
    ///
    /// # Errors
    ///
    /// Rejects with a `TypeError` for a malformed `options` bag, or the core error when focusing fails.
    #[js(rename = "focus")]
    pub async fn focus<'js>(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'js>,
      options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
    ) -> ferrijs::js::Result<()> {
      call_site
        .scope(async move {
          let options = crate::bindings::page::options::timeout_options(&options)?;
          self.inner.focus().options(options).await.into_js_with(&ctx)
        })
        .await
    }

    /// Playwright's `locator.blur`.
    ///
    /// # Errors
    ///
    /// Rejects with a `TypeError` for a malformed `options` bag, or the core error when blurring fails.
    #[js(rename = "blur")]
    pub async fn blur<'js>(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'js>,
      options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
    ) -> ferrijs::js::Result<()> {
      call_site
        .scope(async move {
          let options = crate::bindings::page::options::timeout_options(&options)?;
          self.inner.blur().options(options).await.into_js_with(&ctx)
        })
        .await
    }

    /// Drop a file/data payload onto this element.
    ///
    /// # Errors
    ///
    /// Rejects with a `TypeError` for malformed payload or options, or the core error.
    #[js(rename = "drop")]
    pub async fn drop<'js>(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'js>,
      payload: ferrijs::js::Value<'js>,
      options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
    ) -> ferrijs::js::Result<()> {
      call_site
        .scope(async move {
          let payload = crate::bindings::convert::parse_drop_payload(&ctx, payload)?;
          let opts = crate::bindings::convert::parse_drop_options(&ctx, options)?;
          self.inner.drop(payload).maybe_options(opts).await.into_js_with(&ctx)
        })
        .await
    }

    /// Playwright: `locator.waitFor(options?)`.
    ///
    /// # Errors
    ///
    /// Rejects with a `TypeError` for malformed options, an `Error` for unknown state, or the core error.
    #[js(rename = "waitFor")]
    pub async fn wait_for<'js>(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'js>,
      options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
    ) -> ferrijs::js::Result<()> {
      call_site
        .scope(async move {
          let options = ferridriver::options::WaitOptions {
            strict: None,
            ..crate::bindings::page::parse_wait_options(&ctx, options)?
          };
          self
            .inner
            .wait_for()
            .options(options)
            .await
            .into_js_with(&ctx)
        })
        .await
    }

    // ── Info ──────────────────────────────────────────────────────────────────

    /// Playwright's `locator.count`.
    ///
    /// # Errors
    ///
    /// Rejects with the core error when counting fails.
    #[js(rename = "count")]
    pub async fn count(&self, call_site: crate::bindings::CallSite, ctx: ferrijs::js::Ctx<'_>) -> ferrijs::js::Result<i32> {
      call_site
        .scope(async move {
          self
            .inner
            .count()
            .await
            .into_js_with(&ctx)
            .map(|c| i32::try_from(c).unwrap_or(i32::MAX))
        })
        .await
    }

    /// The locator expression to paste into a test.
    ///
    /// # Errors
    ///
    /// Rejects with the core error when resolving fails.
    #[js(rename = "generateLocator")]
    pub async fn generate_locator(
      &self,
      language: ferrijs::js::Opt<String>,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'_>,
    ) -> ferrijs::js::Result<String> {
      let language = language.0.map_or(ferridriver_codegen::OutputLanguage::TypeScript, |l| {
        ferridriver_codegen::OutputLanguage::parse_cli(&l)
      });
      call_site
        .scope(async move { self.inner.generate_locator(language).await.into_js_with(&ctx) })
        .await
    }

    /// Playwright: `locator.normalize(): Promise<Locator>`.
    ///
    /// # Errors
    ///
    /// Rejects with the core error when resolving fails.
    #[js(rename = "normalize")]
    pub async fn normalize(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'_>,
    ) -> ferrijs::js::Result<LocatorJs> {
      call_site
        .scope(async move { self.inner.normalize().await.into_js_with(&ctx).map(LocatorJs::new) })
        .await
    }

  /// Playwright's `locator.textContent`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when reading `textContent` fails.
  #[js(rename = "textContent")]
  pub async fn text_content<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<crate::bindings::convert::Null<String>> {
    call_site
      .scope(async move {
        let options = crate::bindings::page::options::timeout_options(&options)?;
        self.inner.text_content().options(options).await.into_js_with(&ctx)
      })
      .await
      .map(crate::bindings::convert::Null)
  }

  /// Playwright's `locator.innerText`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when reading `innerText` fails.
  #[js(rename = "innerText")]
  pub async fn inner_text<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<String> {
    call_site
      .scope(async move {
        let options = crate::bindings::page::options::timeout_options(&options)?;
        self.inner.inner_text().options(options).await.into_js_with(&ctx)
      })
      .await
  }

  /// Playwright's `locator.innerHTML`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when reading `innerHTML` fails.
  #[js(rename = "innerHTML")]
  pub async fn inner_html<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<String> {
    call_site
      .scope(async move {
        let options = crate::bindings::page::options::timeout_options(&options)?;
        self.inner.inner_html().options(options).await.into_js_with(&ctx)
      })
      .await
  }

  /// Playwright's `locator.inputValue`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when reading the value fails.
  #[js(rename = "inputValue")]
  pub async fn input_value<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<String> {
    call_site
      .scope(async move {
        let options = crate::bindings::page::options::timeout_options(&options)?;
        self.inner.input_value().options(options).await.into_js_with(&ctx)
      })
      .await
  }

  /// Playwright: `locator.ariaSnapshot(options?: TimeoutOptions &
  /// { mode?: 'ai' | 'default', depth?: number }): Promise<string>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when the snapshot fails.
  #[js(rename = "ariaSnapshot")]
  pub async fn aria_snapshot<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<String> {
    call_site
      .scope(async move {
        let core_opts = aria_snapshot_options(&ctx, options)?;
        self.inner.aria_snapshot().options(core_opts).await.into_js_with(&ctx)
      })
      .await
  }

  /// Playwright: `locator.ariaSnapshotJSON(options?): Promise<AriaSnapshotJSON>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when the snapshot fails.
  #[js(rename = "ariaSnapshotJSON")]
  pub async fn aria_snapshot_json<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move {
        let core_opts = aria_snapshot_options(&ctx, options)?;
        let json = self
          .inner
          .aria_snapshot_json()
          .options(core_opts)
          .await
          .into_js_with(&ctx)?;
        crate::bindings::convert::json_to_js(&ctx, &serde_json::Value::Array(json))
      })
      .await
  }

  /// Playwright's `locator.getAttribute`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when reading the attribute fails.
  #[js(rename = "getAttribute")]
  pub async fn get_attribute<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    name: String,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<crate::bindings::convert::Null<String>> {
    call_site
      .scope(async move {
        let options = crate::bindings::page::options::timeout_options(&options)?;
        self
          .inner
          .get_attribute(&name)
          .options(options)
          .await
          .into_js_with(&ctx)
      })
      .await
      .map(crate::bindings::convert::Null)
  }

  /// Playwright's `locator.isVisible`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when the check fails.
  #[js(rename = "isVisible")]
  pub async fn is_visible<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<bool> {
    call_site
      .scope(async move {
        let options = crate::bindings::page::options::timeout_options(&options)?;
        self.inner.is_visible().options(options).await.into_js_with(&ctx)
      })
      .await
  }

  /// Playwright's `locator.isHidden`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when the check fails.
  #[js(rename = "isHidden")]
  pub async fn is_hidden<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<bool> {
    call_site
      .scope(async move {
        let options = crate::bindings::page::options::timeout_options(&options)?;
        self.inner.is_hidden().options(options).await.into_js_with(&ctx)
      })
      .await
  }

  /// Playwright's `locator.isEnabled`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when the check fails.
  #[js(rename = "isEnabled")]
  pub async fn is_enabled<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<bool> {
    call_site
      .scope(async move {
        let options = crate::bindings::page::options::timeout_options(&options)?;
        self.inner.is_enabled().options(options).await.into_js_with(&ctx)
      })
      .await
  }

  /// Playwright's `locator.isDisabled`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when the check fails.
  #[js(rename = "isDisabled")]
  pub async fn is_disabled<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<bool> {
    call_site
      .scope(async move {
        let options = crate::bindings::page::options::timeout_options(&options)?;
        self.inner.is_disabled().options(options).await.into_js_with(&ctx)
      })
      .await
  }

  /// Playwright's `locator.isChecked`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when the check fails.
  #[js(rename = "isChecked")]
  pub async fn is_checked<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<bool> {
    call_site
      .scope(async move {
        let options = crate::bindings::page::options::timeout_options(&options)?;
        self.inner.is_checked().options(options).await.into_js_with(&ctx)
      })
      .await
  }

  /// Playwright's `locator.isEditable`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when the check fails.
  #[js(rename = "isEditable")]
  pub async fn is_editable<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<bool> {
    call_site
      .scope(async move {
        let options = crate::bindings::page::options::timeout_options(&options)?;
        self.inner.is_editable().options(options).await.into_js_with(&ctx)
      })
      .await
  }

  /// Playwright's `locator.isAttached`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when the check fails.
  #[js(rename = "isAttached")]
  pub async fn is_attached(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
  ) -> ferrijs::js::Result<bool> {
    call_site
      .scope(async move { self.inner.is_attached().await.into_js_with(&ctx) })
      .await
  }

  // ── Drag ──────────────────────────────────────────────────────────────────

  /// Drag this element to `target`. Mirrors Playwright's
  /// `locator.dragTo(target, options?)` per
  /// `packages/playwright-core/types/types.d.ts`.
  ///
  /// Accepts `{ force?, noWaitAfter?, sourcePosition?, targetPosition?,
  /// steps?, timeout?, trial? }`. `strict` is omitted here (present on
  /// Playwright's `page.dragAndDrop` options but not `locator.dragTo`,
  /// because the locator already carries its own strict flag).
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
  /// Playwright name, such as `TimeoutError`, when the drag fails.
  #[js(rename = "dragTo")]
  pub async fn drag_to<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    target: ferrijs::js::Class<'js, LocatorJs>,
    options: Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move {
        let target_inner = target.borrow().inner.clone();
        let opts = crate::bindings::page::parse_drag_options(&ctx, options)?;
        self
          .inner
          .drag_to(&target_inner)
          .maybe_options(opts)
          .await
          .into_js_with(&ctx)
      })
      .await
  }

  // ── All variants ──────────────────────────────────────────────────────────

  /// Playwright: `locator.all(): Promise<Locator[]>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error under its Playwright name, such as `TargetClosedError`, when
  /// resolving the elements fails.
  #[js(rename = "all")]
  pub async fn all(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
  ) -> ferrijs::js::Result<Vec<LocatorJs>> {
    call_site
      .scope(async move {
        let inner = self.inner.all().await.into_js_with(&ctx)?;
        Ok(inner.into_iter().map(LocatorJs::new).collect())
      })
      .await
  }

  /// Playwright's `locator.allTextContents`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error under its Playwright name, such as `TargetClosedError`, when
  /// reading the texts fails.
  #[js(rename = "allTextContents")]
  pub async fn all_text_contents(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
  ) -> ferrijs::js::Result<Vec<String>> {
    call_site
      .scope(async move { self.inner.all_text_contents().await.into_js_with(&ctx) })
      .await
  }

  /// Playwright's `locator.allInnerTexts`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error under its Playwright name, such as `TargetClosedError`, when
  /// reading the texts fails.
  #[js(rename = "allInnerTexts")]
  pub async fn all_inner_texts(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'_>,
  ) -> ferrijs::js::Result<Vec<String>> {
    call_site
      .scope(async move { self.inner.all_inner_texts().await.into_js_with(&ctx) })
      .await
  }

  // ── Evaluation ────────────────────────────────────────────────────────────

  /// Playwright: `locator.evaluate(pageFunction, arg?, options?): Promise<R>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `arg` is cyclic, nested too deeply or out of range, an `Error`
  /// when `arg` holds a function and `options.exposeFunctions` is unset, a `TypeError` for a
  /// malformed `options` bag, and with the core error when the element never resolves or the page
  /// function throws.
  #[js(rename = "evaluate")]
  pub async fn evaluate<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    page_function: ferrijs::js::Value<'js>,
    arg: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move {
        let (source, is_fn) = crate::bindings::convert::extract_page_function(&ctx, page_function)?;
        let serialized = crate::bindings::convert::quickjs_arg_with_functions(
          &ctx,
          arg.0,
          crate::bindings::convert::ArgFunctions::from_options(
            options.0.as_ref(),
            Some(self.inner.page().backend_page_id()),
          )?,
        )?;
        let result = self
          .inner
          .evaluate_serialized(&source, serialized, is_fn)
          .maybe_options(crate::bindings::convert::evaluate_options(options.0.as_ref())?)
          .await
          .into_js_with(&ctx)?;
        crate::bindings::convert::serialized_value_to_quickjs(&ctx, &result)
      })
      .await
  }

  /// Playwright: `locator.waitForFunction(pageFunction, arg?, options?): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `arg` is cyclic, nested too deeply or out of range, an `Error`
  /// when `arg` holds a function, a `TypeError` for a malformed `options` bag, and with the core
  /// error when the page function throws or the wait times out.
  #[js(rename = "waitForFunction")]
  pub async fn wait_for_function<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    page_function: ferrijs::js::Value<'js>,
    arg: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move {
        #[derive(serde::Deserialize, Default)]
        #[serde(rename_all = "camelCase", default)]
        struct JsWaitFnOpts {
          timeout: Option<u64>,
        }
        let (source, is_fn) = crate::bindings::convert::extract_page_function(&ctx, page_function)?;
        let serialized = crate::bindings::convert::quickjs_arg_to_serialized(&ctx, arg.0)?;
        let parsed: JsWaitFnOpts = match options.0 {
          Some(v) if !v.is_undefined() && !v.is_null() => crate::bindings::convert::serde_from_js(&ctx, v)?,
          _ => JsWaitFnOpts::default(),
        };
        self
          .inner
          // A string may be a function too, which is then called.
          .wait_for_function_serialized(&source, serialized, is_fn.filter(|function| *function), parsed.timeout)
          .await
          .into_js_with(&ctx)
      })
      .await
  }

  /// Playwright: `locator.evaluateHandle(pageFunction, arg?, options?): Promise<JSHandle>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `arg` is cyclic, nested too deeply or out of range, an `Error`
  /// when `arg` holds a function and `options.exposeFunctions` is unset, a `TypeError` for a
  /// malformed `options` bag, and with the core error when the element never resolves or the page
  /// function throws.
  #[js(rename = "evaluateHandle")]
  pub async fn evaluate_handle<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    page_function: ferrijs::js::Value<'js>,
    arg: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<crate::bindings::js_handle::HandleJs> {
    call_site
      .scope(async move {
        let (source, is_fn) = crate::bindings::convert::extract_page_function(&ctx, page_function)?;
        let serialized = crate::bindings::convert::quickjs_arg_with_functions(
          &ctx,
          arg.0,
          crate::bindings::convert::ArgFunctions::from_options(
            options.0.as_ref(),
            Some(self.inner.page().backend_page_id()),
          )?,
        )?;
        let handle = self
          .inner
          .evaluate_handle_serialized(&source, serialized, is_fn)
          .maybe_options(crate::bindings::convert::evaluate_options(options.0.as_ref())?)
          .await
          .into_js_with(&ctx)?;
        Ok(crate::bindings::js_handle::HandleJs(handle))
      })
      .await
  }

  /// Playwright: `locator.evaluateAll(pageFunction, arg?): Promise<R>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `arg` is cyclic, nested too deeply or out of range, an `Error`
  /// when `arg` holds a function, and with the core error when the page function throws or the page
  /// is gone.
  #[js(rename = "evaluateAll")]
  pub async fn evaluate_all<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: ferrijs::js::Ctx<'js>,
    page_function: ferrijs::js::Value<'js>,
    arg: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    call_site
      .scope(async move {
        let (source, is_fn) = crate::bindings::convert::extract_page_function(&ctx, page_function)?;
        let serialized = crate::bindings::convert::quickjs_arg_to_serialized(&ctx, arg.0)?;
        let result = self
          .inner
          .evaluate_all_serialized(&source, serialized, is_fn)
          .await
          .into_js_with(&ctx)?;
        crate::bindings::convert::serialized_value_to_quickjs(&ctx, &result)
      })
      .await
  }
}
}
