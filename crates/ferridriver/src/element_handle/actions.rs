//! Interaction and mutation actions on [`ElementHandle`] (click, fill, check, press, select, upload, screenshot).

use crate::error::{FerriError, Result};

use super::{ElementHandle, empty_arg};

impl ElementHandle {
  // ── Actions (Phase E) ─────────────────────────────────────────────────

  /// Playwright: `elementHandle.click(options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Delegates through the temp-tag Locator bridge so every option
  /// (button, clickCount, delay, modifiers, position, force, trial,
  /// timeout) is honored by the shared Locator click dispatch.
  ///
  /// # Errors
  ///
  /// Forwards Locator's `click` error.
  #[track_caller]
  pub fn click(&self) -> crate::action::Action<'static, crate::options::ClickOptions, ()> {
    let handle = self.clone();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.click_impl(Some(opts)).await }))
  }

  pub(crate) async fn click_impl(&self, opts: Option<crate::options::ClickOptions>) -> Result<()> {
    self
      .page()
      .traced_as(
        "ElementHandle",
        "click",
        serde_json::json!({}),
        self.click_untraced(opts),
      )
      .await
  }

  async fn click_untraced(&self, opts: Option<crate::options::ClickOptions>) -> Result<()> {
    self.ensure_live()?;
    let locator = self.tagged().await?;
    let result = locator.click_impl(opts).await;
    self.temp_untag().await;
    result
  }

  /// Playwright: `elementHandle.dblclick(options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Delegates through the temp-tag Locator bridge.
  ///
  /// # Errors
  ///
  /// Forwards Locator's `dblclick` error.
  #[track_caller]
  pub fn dblclick(&self) -> crate::action::Action<'static, crate::options::DblClickOptions, ()> {
    let handle = self.clone();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.dblclick_impl(Some(opts)).await }))
  }

  pub(crate) async fn dblclick_impl(&self, opts: Option<crate::options::DblClickOptions>) -> Result<()> {
    self
      .page()
      .traced_as(
        "ElementHandle",
        "dblclick",
        serde_json::json!({}),
        self.dblclick_untraced(opts),
      )
      .await
  }

  async fn dblclick_untraced(&self, opts: Option<crate::options::DblClickOptions>) -> Result<()> {
    self.ensure_live()?;
    let locator = self.tagged().await?;
    let result = locator.dblclick_impl(opts).await;
    self.temp_untag().await;
    result
  }

  /// Playwright: `elementHandle.hover(options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Delegates through the temp-tag Locator bridge.
  ///
  /// # Errors
  ///
  /// Forwards Locator's `hover` error.
  #[track_caller]
  pub fn hover(&self) -> crate::action::Action<'static, crate::options::HoverOptions, ()> {
    let handle = self.clone();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.hover_impl(Some(opts)).await }))
  }

  pub(crate) async fn hover_impl(&self, opts: Option<crate::options::HoverOptions>) -> Result<()> {
    self
      .page()
      .traced_as(
        "ElementHandle",
        "hover",
        serde_json::json!({}),
        self.hover_untraced(opts),
      )
      .await
  }

  async fn hover_untraced(&self, opts: Option<crate::options::HoverOptions>) -> Result<()> {
    self.ensure_live()?;
    let locator = self.tagged().await?;
    let result = locator.hover_impl(opts).await;
    self.temp_untag().await;
    result
  }

  /// Playwright: `elementHandle.type(text, options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Delegates through the temp-tag Locator bridge so `delay` and
  /// `timeout` are honored by the shared `Locator::type` dispatch.
  ///
  /// # Errors
  ///
  /// Forwards Locator's `type` error.
  #[track_caller]
  pub fn type_text(&self, text: impl AsRef<str>) -> crate::action::Action<'static, crate::options::TypeOptions, ()> {
    self.type_text_action(text.as_ref())
  }

  #[track_caller]
  fn type_text_action(&self, text: &str) -> crate::action::Action<'static, crate::options::TypeOptions, ()> {
    let handle = self.clone();
    let text = text.to_string();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.type_str_impl(&text, Some(opts)).await }))
  }

  pub(crate) async fn type_str_impl(&self, text: &str, opts: Option<crate::options::TypeOptions>) -> Result<()> {
    self
      .page()
      .traced_as(
        "ElementHandle",
        "type",
        serde_json::json!({ "text": text }),
        self.type_str_untraced(text, opts),
      )
      .await
  }

  async fn type_str_untraced(&self, text: &str, opts: Option<crate::options::TypeOptions>) -> Result<()> {
    self.ensure_live()?;
    let locator = self.tagged().await?;
    let result = locator.type_impl(text, opts).await;
    self.temp_untag().await;
    result
  }

  /// Playwright: `elementHandle.focus()`. JS `el.focus()`.
  ///
  /// # Errors
  ///
  /// Forwards page-side / protocol error.
  pub async fn focus(&self) -> Result<()> {
    self
      .page()
      .traced_as("ElementHandle", "focus", serde_json::json!({}), async {
        self.ensure_live()?;
        self
          .js_handle
          .evaluate_serialized("el => { el.focus(); }", empty_arg(), Some(true))
          .await
          .map(|_| ())
      })
      .await
  }

  /// Playwright: `elementHandle.scrollIntoViewIfNeeded(options?: { timeout? })`,
  /// once the element has a box and stands still.
  ///
  /// # Errors
  ///
  /// When the element is no longer in its document, or has no box in time.
  #[track_caller]
  pub fn scroll_into_view_if_needed(&self) -> crate::action::Action<'static, crate::options::TimeoutOptions, ()> {
    let handle = self.clone();
    crate::action::Action::new(move |opts: crate::options::TimeoutOptions| {
      Box::pin(async move {
        let name = "scrollIntoViewIfNeeded";
        let page = handle.page().inner();
        let scroll = handle.retry("scroll into view", opts.timeout, || async {
          crate::actions::scroll_into_view(handle.any_element(), page).await
        });
        handle
          .page()
          .traced_as("ElementHandle", name, serde_json::json!({}), scroll)
          .await
      })
    })
  }

  /// Playwright's `_retryAction` for what only the element itself answers:
  /// try until it is in the state the action takes it in.
  pub(super) async fn retry<T: Send, F: Future<Output = Result<T>> + Send>(
    &self,
    action: &str,
    timeout: Option<u64>,
    attempt: impl Fn() -> F + Send + Sync,
  ) -> Result<T> {
    self.ensure_live()?;
    let page = self.page();
    let timeout = timeout.unwrap_or_else(|| page.default_timeout());
    let deadline = (timeout > 0).then(|| std::time::Instant::now() + std::time::Duration::from_millis(timeout));
    let mut log = vec![format!("attempting {action} action")];
    let budget = crate::operation_budget::OperationBudget::operation(timeout)?;
    let attempts = budget.scope(async {
      let mut tries = 0usize;
      loop {
        let backoffs = crate::locator::Locator::RETRY_BACKOFFS_MS;
        let pause = std::time::Duration::from_millis(backoffs[tries.min(backoffs.len() - 1)]);
        tries += 1;
        let left = deadline.map(|deadline| deadline.saturating_duration_since(std::time::Instant::now()));
        crate::abort::sleep(left.map_or(pause, |left| pause.min(left))).await;
        if deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline) {
          return Err(FerriError::call_timeout(action, timeout).with_call_log(std::mem::take(&mut log)));
        }
        crate::locator_handler::perform_checkpoint(page, deadline, &mut |line| log.push(line)).await;
        match crate::abort::guard(attempt()).await {
          Err(error) if crate::locator::is_gone(&error) => return Err(crate::locator::not_attached()),
          Err(error) if crate::locator::retries(&error) => {
            let line = format!("  {}", crate::locator::action_log_line(&error.to_string()));
            if !log.contains(&line) {
              log.push(line);
              log.push(format!("retrying {action} action"));
            }
          },
          Err(_) if deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline) => {},
          done => return done,
        }
      }
    });
    let done = page.while_open(attempts).await;
    if done.is_ok() {
      page.inner().shared().events_read().await;
    }
    done
  }

  /// Playwright: `elementHandle.screenshot(opts?): Promise<Buffer>`.
  /// Captures the element's bounding rect via the backend's native
  /// element screenshot path.
  ///
  /// # Errors
  ///
  /// Forwards the backend's screenshot error.
  #[track_caller]
  pub fn screenshot(&self) -> crate::action::Action<'static, crate::options::ElementScreenshotOptions, Vec<u8>> {
    let handle = self.clone();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.screenshot_impl(opts).await }))
  }

  pub(crate) async fn screenshot_impl(&self, opts: crate::options::ElementScreenshotOptions) -> Result<Vec<u8>> {
    self.ensure_live()?;
    let request = crate::screenshotter::Request::from(&opts);
    let format = request.validate(None)?;
    let page = self.page().clone();
    let _turn = page.screenshot_turn().await?;
    let bytes = self
      .retry("take screenshot", opts.timeout, || async {
        crate::screenshotter::screenshot_resolved_element(&page, self.any_element(), format, &request).await
      })
      .await?;
    if let Some(ref path) = opts.path {
      if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
      {
        let _ = tokio::fs::create_dir_all(parent).await;
      }
      tokio::fs::write(path, &bytes)
        .await
        .map_err(|e| crate::error::FerriError::io(format!("screenshot write {}", path.display()), e))?;
    }
    Ok(bytes)
  }

  // ── Action methods (Playwright parity — delegate via temp-tag) ─────────

  /// Playwright: `elementHandle.fill(value, options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  ///
  /// # Errors
  ///
  /// Forwards Locator's `fill` error.
  #[track_caller]
  pub fn fill(&self, value: impl AsRef<str>) -> crate::action::Action<'static, crate::options::FillOptions, ()> {
    self.fill_action(value.as_ref())
  }

  #[track_caller]
  fn fill_action(&self, value: &str) -> crate::action::Action<'static, crate::options::FillOptions, ()> {
    let handle = self.clone();
    let value = value.to_string();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.fill_impl(&value, Some(opts)).await }))
  }

  pub(crate) async fn fill_impl(&self, value: &str, opts: Option<crate::options::FillOptions>) -> Result<()> {
    self.ensure_live()?;
    let locator = self.tagged().await?;
    let result = locator.fill_impl(value, opts).await;
    self.temp_untag().await;
    result
  }

  /// Playwright: `elementHandle.check(options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  ///
  /// # Errors
  ///
  /// Forwards Locator's `check` error.
  #[track_caller]
  pub fn check(&self) -> crate::action::Action<'static, crate::options::CheckOptions, ()> {
    let handle = self.clone();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.check_impl(Some(opts)).await }))
  }

  pub(crate) async fn check_impl(&self, opts: Option<crate::options::CheckOptions>) -> Result<()> {
    self.ensure_live()?;
    let locator = self.tagged().await?;
    let result = locator.check_impl(opts).await;
    self.temp_untag().await;
    result
  }

  /// Playwright: `elementHandle.uncheck(options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  ///
  /// # Errors
  ///
  /// Forwards Locator's `uncheck` error.
  #[track_caller]
  pub fn uncheck(&self) -> crate::action::Action<'static, crate::options::CheckOptions, ()> {
    let handle = self.clone();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.uncheck_impl(Some(opts)).await }))
  }

  pub(crate) async fn uncheck_impl(&self, opts: Option<crate::options::CheckOptions>) -> Result<()> {
    self.ensure_live()?;
    let locator = self.tagged().await?;
    let result = locator.uncheck_impl(opts).await;
    self.temp_untag().await;
    result
  }

  /// Playwright: `elementHandle.setChecked(checked, options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  ///
  /// # Errors
  ///
  /// Forwards Locator's `set_checked` error.
  #[track_caller]
  pub fn set_checked(&self, checked: bool) -> crate::action::Action<'static, crate::options::CheckOptions, ()> {
    let handle = self.clone();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.set_checked_impl(checked, Some(opts)).await }))
  }

  pub(crate) async fn set_checked_impl(&self, checked: bool, opts: Option<crate::options::CheckOptions>) -> Result<()> {
    self.ensure_live()?;
    let locator = self.tagged().await?;
    let result = locator.set_checked_impl(checked, opts).await;
    self.temp_untag().await;
    result
  }

  /// Playwright: `elementHandle.tap(options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  ///
  /// # Errors
  ///
  /// Forwards Locator's `tap` error.
  #[track_caller]
  pub fn tap(&self) -> crate::action::Action<'static, crate::options::TapOptions, ()> {
    let handle = self.clone();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.tap_impl(Some(opts)).await }))
  }

  pub(crate) async fn tap_impl(&self, opts: Option<crate::options::TapOptions>) -> Result<()> {
    self.ensure_live()?;
    let locator = self.tagged().await?;
    let result = locator.tap_impl(opts).await;
    self.temp_untag().await;
    result
  }

  /// Playwright: `elementHandle.press(key, options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  ///
  /// # Errors
  ///
  /// Forwards Locator's `press` error.
  #[track_caller]
  pub fn press(&self, key: impl AsRef<str>) -> crate::action::Action<'static, crate::options::PressOptions, ()> {
    self.press_action(key.as_ref())
  }

  #[track_caller]
  fn press_action(&self, key: &str) -> crate::action::Action<'static, crate::options::PressOptions, ()> {
    let handle = self.clone();
    let key = key.to_string();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.press_impl(&key, Some(opts)).await }))
  }

  pub(crate) async fn press_impl(&self, key: &str, opts: Option<crate::options::PressOptions>) -> Result<()> {
    self.ensure_live()?;
    let locator = self.tagged().await?;
    let result = locator.press_impl(key, opts).await;
    self.temp_untag().await;
    result
  }

  /// Playwright: `elementHandle.dispatchEvent(type, eventInit)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// `eventInit` mirrors Playwright's `EventInit` — a plain JS object
  /// merged into the event's `{bubbles, cancelable, composed}` defaults.
  ///
  /// # Errors
  ///
  /// Forwards Locator's `dispatch_event` error.
  #[track_caller]
  pub fn dispatch_event(
    &self,
    event_type: impl AsRef<str>,
  ) -> crate::action::Action<'static, crate::options::DispatchEventOptions, ()> {
    self.dispatch_event_action(event_type.as_ref())
  }

  #[track_caller]
  fn dispatch_event_action(
    &self,
    event_type: &str,
  ) -> crate::action::Action<'static, crate::options::DispatchEventOptions, ()> {
    let handle = self.clone();
    let event_type = event_type.to_string();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.dispatch_event_impl(&event_type, opts).await }))
  }

  pub(crate) async fn dispatch_event_impl(
    &self,
    event_type: &str,
    opts: crate::options::DispatchEventOptions,
  ) -> Result<()> {
    self.ensure_live()?;
    let locator = self.tagged().await?;
    let result = locator.dispatch_event_impl(event_type, opts).await;
    self.temp_untag().await;
    result
  }

  /// Playwright: `elementHandle.selectOption(values, options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  ///
  /// # Errors
  ///
  /// Forwards Locator's `select_option` error.
  #[track_caller]
  pub fn select_option(
    &self,
    values: impl Into<crate::options::SelectOptionValues>,
  ) -> crate::action::Action<'static, crate::options::SelectOptionOptions, Vec<String>> {
    let values = values.into().0;
    let handle = self.clone();
    crate::action::Action::new(move |opts| Box::pin(async move { handle.select_option_impl(values, Some(opts)).await }))
  }

  pub(crate) async fn select_option_impl(
    &self,
    values: Vec<crate::options::SelectOptionValue>,
    opts: Option<crate::options::SelectOptionOptions>,
  ) -> Result<Vec<String>> {
    self.ensure_live()?;
    let locator = self.tagged().await?;
    let result = locator.select_option_impl(values, opts).await;
    self.temp_untag().await;
    result
  }

  /// Playwright: `elementHandle.selectText(options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// Focuses the element and selects all its text — `<input>` /
  /// `<textarea>` via `select()`, content-editable via a document
  /// range, anything else falls through without error.
  ///
  /// # Errors
  ///
  /// Forwards page-side / protocol errors.
  #[track_caller]
  pub fn select_text(&self) -> crate::action::Action<'static, crate::options::SelectTextOptions, ()> {
    let handle = self.clone();
    crate::action::Action::new(move |opts: crate::options::SelectTextOptions| {
      Box::pin(async move {
        let force = opts.force.unwrap_or(false);
        handle
          .retry("selectText", opts.timeout, || async {
            crate::actions::select_text(handle.any_element(), handle.page().inner(), force).await
          })
          .await
      })
    })
  }

  /// Playwright: `elementHandle.setInputFiles(files, options?)`
  /// (`packages/playwright-core/src/client/elementHandle.ts`).
  /// The input need not be in the document: pages make one, click it, and never attach it.
  ///
  /// # Errors
  ///
  /// Forwards Locator's `set_input_files` error.
  #[track_caller]
  pub fn set_input_files(
    &self,
    files: impl Into<crate::options::InputFiles>,
  ) -> crate::action::Action<'static, crate::options::SetInputFilesOptions, ()> {
    let files = files.into();
    let handle = self.clone();
    crate::action::Action::new(move |opts| {
      Box::pin(async move { handle.set_input_files_impl(files, Some(opts)).await })
    })
  }

  pub(crate) async fn set_input_files_impl(
    &self,
    files: crate::options::InputFiles,
    opts: Option<crate::options::SetInputFilesOptions>,
  ) -> Result<()> {
    self.ensure_live()?;
    let page = self.page();
    let timeout = opts
      .and_then(|opts| opts.timeout)
      .unwrap_or_else(|| page.default_timeout());
    let set = async {
      let files = crate::locator::FilesToSet::read(&files, page).await?;
      let found = crate::locator::FilesFor::Handle(self);
      crate::locator::set_files_on(self.any_element(), page, found, &files).await?;
      page.inner().shared().events_read().await;
      Ok(())
    };
    if timeout == 0 {
      return set.await;
    }
    tokio::time::timeout(std::time::Duration::from_millis(timeout), set)
      .await
      .map_err(|_| FerriError::call_timeout("setInputFiles", timeout))?
  }

  /// Atomically inject a secret/credential string directly into this verified
  /// DOM element handle without emitting trace spans, invoking [`crate::heal::HealHook`],
  /// performing a second selector lookup, or issuing a separate focus round-trip
  /// (preventing focus-jacking TOCTOU and plaintext leakage).
  ///
  /// Uses native `HTMLInputElement.prototype.value` / `HTMLTextAreaElement.prototype.value`
  /// setters (so controlled React/Vue/Angular inputs observe the update) and
  /// dispatches `input` (with `data: null`) and `change` events.
  ///
  /// # Errors
  ///
  /// Returns an error if the handle is disposed, disconnected, disabled,
  /// read-only, or not a fillable text/credential input.
  pub(crate) async fn fill_secret_atomic(&self, value: &str) -> Result<()> {
    #[derive(serde::Deserialize)]
    struct AtomicFillOutcome {
      ok: bool,
      #[serde(default)]
      error: Option<String>,
    }

    self.ensure_live()?;
    let arg = crate::protocol::argument_from_serde(&value)?;
    let raw = self
      .js_handle
      .evaluate_serialized(
        "(el, value) => { \
          if (!el || !el.isConnected) { \
            return { ok: false, error: 'element is not connected to a live document' }; \
          } \
          const tag = (el.tagName || '').toUpperCase(); \
          const win = el.ownerDocument && el.ownerDocument.defaultView; \
          if (el.disabled) { \
            return { ok: false, error: 'element is disabled' }; \
          } \
          if (el.readOnly && (tag === 'INPUT' || tag === 'TEXTAREA')) { \
            return { ok: false, error: 'element is readonly' }; \
          } \
          if (el.isContentEditable) { \
            el.textContent = value; \
          } else if (tag === 'TEXTAREA') { \
            const proto = win && win.HTMLTextAreaElement ? win.HTMLTextAreaElement.prototype : HTMLTextAreaElement.prototype; \
            const desc = Object.getOwnPropertyDescriptor(proto, 'value'); \
            if (desc && typeof desc.set === 'function') { \
              desc.set.call(el, value); \
            } else { \
              el.value = value; \
            } \
          } else if (tag === 'INPUT') { \
            const proto = win && win.HTMLInputElement ? win.HTMLInputElement.prototype : HTMLInputElement.prototype; \
            const desc = Object.getOwnPropertyDescriptor(proto, 'value'); \
            if (desc && typeof desc.set === 'function') { \
              desc.set.call(el, value); \
            } else { \
              el.value = value; \
            } \
          } else { \
            return { ok: false, error: 'element is not a fillable text or credential input' }; \
          } \
          try { \
            const InputEv = (win && typeof win.InputEvent === 'function') ? win.InputEvent : (typeof InputEvent === 'function' ? InputEvent : null); \
            const Ev = (win && typeof win.Event === 'function') ? win.Event : Event; \
            const inputEv = InputEv \
              ? new InputEv('input', { bubbles: true, composed: true, data: null, inputType: 'insertReplacementText' }) \
              : new Ev('input', { bubbles: true, composed: true }); \
            el.dispatchEvent(inputEv); \
            el.dispatchEvent(new Ev('change', { bubbles: true })); \
          } catch (_) { \
            el.dispatchEvent(new Event('input', { bubbles: true, composed: true })); \
            el.dispatchEvent(new Event('change', { bubbles: true })); \
          } \
          return { ok: true }; \
        }",
        arg,
        Some(true),
      )
      .await?;

    let outcome: AtomicFillOutcome = crate::protocol::result_to_serde(&raw)?;
    if outcome.ok {
      Ok(())
    } else {
      Err(FerriError::evaluation(outcome.error.unwrap_or_else(|| {
        "atomic secret fill rejected by target element".to_owned()
      })))
    }
  }
}
