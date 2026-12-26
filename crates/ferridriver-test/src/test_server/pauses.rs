//! Going through a test call by call from UI mode, by the debugger that its browser context has.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ferridriver::debugger::{ContextDebugger, DebuggerListenerId};
use serde_json::{Value, json};

use super::Events;
use crate::debug::{DebugHook, DebugTest};

/// The tests that a run holds, one at a time.
pub struct Pauses {
  is_armed: AtomicBool,
  events: Events,
  live: Mutex<Option<(ContextDebugger, DebuggerListenerId)>>,
}

impl Pauses {
  #[must_use]
  pub fn new(events: Events) -> Arc<Self> {
    Arc::new(Self {
      is_armed: AtomicBool::new(false),
      events,
      live: Mutex::default(),
    })
  }

  /// Whether tests stop before each call from now on.
  pub fn arm(&self, on: bool) {
    self.is_armed.store(on, Ordering::Release);
  }

  /// Do the call that the test stands before, and stop at the next.
  pub fn step(&self) {
    if let Some((debugger, _)) = &*self.live() {
      debugger.next();
    }
  }

  pub fn resume(&self) {
    if let Some((debugger, _)) = &*self.live() {
      debugger.resume();
    }
  }

  fn live(&self) -> MutexGuard<'_, Option<(ContextDebugger, DebuggerListenerId)>> {
    self.live.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn let_go(&self) {
    let live = self.live().take();
    if let Some((debugger, listener)) = live {
      debugger.off_paused_state_changed(listener);
      debugger.resume();
      tell(&self.events, &Value::Null);
    }
  }
}

fn tell(events: &Events, at: &Value) {
  events.send("testPaused", json!({ "at": at }));
}

#[async_trait::async_trait]
impl DebugHook for Pauses {
  fn is_armed(&self) -> bool {
    self.is_armed.load(Ordering::Acquire)
  }

  async fn test_starting(&self, test: DebugTest) {
    let DebugTest { test, debugger, .. } = test;
    let events = self.events.clone();
    let told = debugger.clone();
    let listener = debugger.on_paused_state_changed(Arc::new(move || {
      let at = told.paused_details().map(|paused| {
        let location = &paused.location;
        let location = location.line.map(|line| json!({ "file": location.file, "line": line }));
        json!({ "test": test, "title": paused.title, "location": location })
      });
      tell(&events, &at.unwrap_or_default());
    }));
    debugger.request_pause();
    *self.live() = Some((debugger, listener));
  }

  async fn test_failed(&self, _test: DebugTest) {}

  async fn test_finished(&self) {
    self.let_go();
  }
}
