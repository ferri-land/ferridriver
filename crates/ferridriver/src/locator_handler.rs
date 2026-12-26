//! Locator handler registry — Playwright's `addLocatorHandler` /
//! `removeLocatorHandler`.
//!
//! A handler watches a locator (typically an overlay/modal). Before every
//! actionability retry the registry checks each handler's locator for
//! visibility; when visible, the handler callback runs (it dismisses the
//! overlay), the registry waits for the locator to become hidden (unless
//! `no_wait_after`), then the original action continues.
//!
//! Unlike Playwright, ferridriver has no client/server split: the handler
//! callback runs in-process. The registry therefore stores the callback
//! directly rather than emitting a `locatorHandlerTriggered` event.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Instant;

use crate::error::Result;
use crate::locator::Locator;
use crate::options::AddLocatorHandlerOptions;

/// Callback invoked when a registered handler's locator becomes visible.
/// Receives a [`Locator`] bound to the handler's selector (matching
/// Playwright's `handler(locator)` signature).
pub type LocatorHandlerFn = Arc<dyn Fn(Locator) -> Pin<Box<dyn Future<Output = Result<()>> + Send>> + Send + Sync>;

impl crate::page::Page {
  /// Playwright: `page.addLocatorHandler(locator, handler, options?: {
  /// times?, noWaitAfter? })`. `handler` runs whenever `locator`, an overlay
  /// for one, is visible as something on the page is about to be acted on.
  /// The action goes on once the overlay is hidden.
  ///
  /// ```no_run
  /// # use ferridriver::prelude::*;
  /// # async fn example(browser: Browser, context: BrowserContext, page: Page, locator: Locator, frame: Frame) -> Result<()> {
  /// page
  ///   .add_locator_handler(page.get_by_text("Subscribe?"), |overlay| async move {
  ///     overlay.get_by_role("button").name("No thanks").click().await
  ///   })
  ///   .times(1)
  ///   .await?;
  /// # Ok(())
  /// # }
  /// ```
  ///
  /// # Errors
  ///
  /// As [`Self::register_locator_handler`].
  #[track_caller]
  pub fn add_locator_handler<Fut: Future<Output = Result<()>> + Send + 'static>(
    &self,
    locator: impl Into<Locator>,
    handler: impl Fn(Locator) -> Fut + Send + Sync + 'static,
  ) -> crate::action::Action<'_, AddLocatorHandlerOptions, crate::disposable::Disposable> {
    let locator = locator.into();
    crate::action::Action::new(move |options| {
      let handler: LocatorHandlerFn = Arc::new(move |overlay| Box::pin(handler(overlay)));
      Box::pin(async move { self.register_locator_handler(&locator, handler, options) })
    })
  }

  /// [`Self::add_locator_handler`] for a handler already shared, as a binding
  /// layer holds one. `times: Some(0)` registers nothing.
  ///
  /// # Errors
  ///
  /// Returns an error if `locator` is not of this page's main frame, or its
  /// selector does not parse.
  pub fn register_locator_handler(
    &self,
    locator: &Locator,
    handler: LocatorHandlerFn,
    options: AddLocatorHandlerOptions,
  ) -> Result<crate::disposable::Disposable> {
    if !locator.frame.is_main_frame() {
      return Err(crate::error::FerriError::protocol(
        "addLocatorHandler",
        "Locator must belong to the main frame of this page",
      ));
    }
    let selector = locator.query_selector()?.into_owned();
    let registered = self.locator_handlers().register(selector, handler, options);
    let page = self.clone();
    Ok(crate::disposable::Disposable::new(move || async move {
      if let Some(uid) = registered {
        page.locator_handlers().remove(uid);
      }
      Ok(())
    }))
  }

  /// Playwright: `page.removeLocatorHandler(locator)`: every handler added
  /// for `locator`.
  pub fn remove_locator_handler(&self, locator: &Locator) {
    // A selector that does not parse was never registered.
    if let Ok(selector) = locator.query_selector() {
      self.locator_handlers().remove_by_selector(&selector);
    }
  }
}

struct LocatorHandlerEntry {
  uid: u64,
  /// Selector used both for the visibility checkpoint and for building the
  /// [`Locator`] passed to the callback.
  selector: String,
  callback: LocatorHandlerFn,
  /// Remaining invocations. `None` means unlimited. `Some(0)` is removed.
  times: Option<u32>,
  /// When true, skip waiting for the locator to become hidden after the
  /// handler runs (Playwright `noWaitAfter`).
  no_wait_after: bool,
}

/// Registry of locator handlers stored on a [`crate::page::Page`].
///
#[derive(Default)]
pub(crate) struct LocatorHandlerRegistry {
  inner: Mutex<RegistryState>,
}

#[derive(Default)]
struct RegistryState {
  handlers: Vec<LocatorHandlerEntry>,
  next_uid: u64,
  /// An action waits for a handler. As long as one does, or `calling`, no
  /// other runs them: what a handler itself does must not wait for it.
  waiting: bool,
  /// A handler was called and is not done, though the action that called it
  /// may have run out of time.
  calling: bool,
}

impl LocatorHandlerRegistry {
  fn state(&self) -> std::sync::MutexGuard<'_, RegistryState> {
    self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
  }

  /// The handler to call, counted as a call of it, the last one it takes
  /// removing it.
  fn call(&self, uid: u64) -> Option<(LocatorHandlerFn, bool)> {
    let mut state = self.state();
    let index = state.handlers.iter().position(|handler| handler.uid == uid)?;
    let handler = &mut state.handlers[index];
    let call = (Arc::clone(&handler.callback), handler.no_wait_after);
    if let Some(times) = &mut handler.times {
      *times = times.saturating_sub(1);
      if *times == 0 {
        state.handlers.remove(index);
      }
    }
    state.calling = true;
    Some(call)
  }

  /// Register a handler for `selector`. Returns the assigned uid. A `times`
  /// of `Some(0)` registers nothing and returns `None`.
  pub(crate) fn register(
    &self,
    selector: String,
    callback: LocatorHandlerFn,
    options: AddLocatorHandlerOptions,
  ) -> Option<u64> {
    let AddLocatorHandlerOptions { times, no_wait_after } = options;
    if times == Some(0) {
      return None;
    }
    let mut state = self.state();
    state.next_uid += 1;
    let uid = state.next_uid;
    state.handlers.push(LocatorHandlerEntry {
      uid,
      selector,
      callback,
      times,
      no_wait_after: no_wait_after == Some(true),
    });
    Some(uid)
  }

  /// Remove every handler whose selector equals `selector` (Playwright's
  /// `removeLocatorHandler(locator)` compares by locator equality, which for
  /// our purposes is selector-string equality).
  pub(crate) fn remove_by_selector(&self, selector: &str) {
    let mut state = self.state();
    state.handlers.retain(|h| h.selector != selector);
  }

  fn remove(&self, uid: u64) {
    let mut state = self.state();
    state.handlers.retain(|handler| handler.uid != uid);
  }

  fn is_empty(&self) -> bool {
    self.state().handlers.is_empty()
  }
}

impl crate::page::Page {
  /// Run the handlers of the locators that are visible, as every look of an
  /// action, a `waitFor()` and an assertion does first.
  ///
  /// Answers with the lines for the call log.
  pub async fn run_locator_handlers(&self, deadline: Option<Instant>) -> Vec<String> {
    let mut lines = Vec::new();
    perform_checkpoint(self, deadline, &mut |line| lines.push(line)).await;
    lines
  }
}

/// Playwright's `_performLocatorHandlersCheckpoint`: call each handler whose
/// locator is visible, then wait for the locator to be hidden, unless the
/// handler has `noWaitAfter`. The waits end at `deadline`; a handler goes on
/// past it. `log` takes the lines of the action's call log.
///
/// What a handler or a look fails with is not the action's failure: that
/// tries on, and runs out of time where the locator stays.
pub(crate) async fn perform_checkpoint(
  page: &crate::page::Page,
  deadline: Option<Instant>,
  log: &mut (dyn FnMut(String) + Send),
) {
  if !page.locator_handlers().is_empty() {
    Box::pin(call_handlers(page, deadline, log)).await;
  }
}

async fn call_handlers(page: &crate::page::Page, deadline: Option<Instant>, log: &mut (dyn FnMut(String) + Send)) {
  let registry = page.locator_handlers();
  {
    let mut state = registry.state();
    if state.waiting || state.calling {
      return;
    }
    state.waiting = true;
  }
  let _waiting = Waiting(registry);
  let handlers: Vec<(u64, String)> = {
    let state = registry.state();
    state.handlers.iter().map(|h| (h.uid, h.selector.clone())).collect()
  };

  for (uid, selector) in handlers {
    let locator = page.locator(&selector);
    if !locator.is_visible().await.unwrap_or(false) {
      continue;
    }
    let Some((callback, no_wait_after)) = registry.call(uid) else {
      continue;
    };
    let name = crate::locator_generator::as_locator(&selector);
    log(format!("  found {name}, intercepting action to run the handler"));
    let calling = Calling(page.clone());
    let called = tokio::spawn({
      let locator = locator.clone();
      async move {
        let _calling = calling;
        let _ = callback(locator).await;
      }
    });
    if until(deadline, called).await.is_none() {
      return;
    }
    if no_wait_after {
      log("  locator handler has finished".into());
    } else {
      log(format!(
        "  locator handler has finished, waiting for {name} to be hidden"
      ));
      if let Ok(Some(preview)) = locator.preview_visible().await {
        log(format!("  locator resolved to visible {preview}"));
      }
      if until(deadline, hidden(&locator)).await.is_none() {
        return;
      }
    }
    log("  interception handler has finished, continuing".into());
  }
}

/// What `future` gives, or nothing once `deadline` or the abort of the action
/// comes first.
async fn until<T>(deadline: Option<Instant>, future: impl Future<Output = T>) -> Option<T> {
  let out_of_time = async {
    match deadline {
      Some(deadline) => tokio::time::sleep_until(deadline.into()).await,
      None => std::future::pending().await,
    }
  };
  let signal = crate::abort::current();
  let aborted = async {
    match &signal {
      Some(signal) => signal.aborted().await,
      None => std::future::pending().await,
    }
  };
  tokio::select! {
    done = future => Some(done),
    () = out_of_time => None,
    () = aborted => None,
  }
}

struct Waiting<'a>(&'a LocatorHandlerRegistry);

impl Drop for Waiting<'_> {
  fn drop(&mut self) {
    self.0.state().waiting = false;
  }
}

struct Calling(crate::page::Page);

impl Drop for Calling {
  fn drop(&mut self) {
    self.0.locator_handlers().state().calling = false;
  }
}

async fn hidden(locator: &Locator) {
  while locator.is_visible().await.unwrap_or(false) {
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
  }
}
