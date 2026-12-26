//! Going through a test call by call from UI mode, by the debugger that its browser context has.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ferridriver::debugger::{ContextDebugger, DebuggerListenerId};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use crate::debug::{DebugHook, DebugTest, Order, TellPaused};

/// The tests that a run holds, one at a time.
pub(crate) struct Pauses {
  is_armed: AtomicBool,
  tell: Arc<dyn Fn(Value) + Send + Sync>,
  live: Mutex<Option<(ContextDebugger, DebuggerListenerId)>>,
  /// The tests of another process that run now.
  elsewhere: Mutex<Option<UnboundedSender<Order>>>,
}

/// Have the tests of this process stop before each call, `tell` where they do, and answer whom to
/// ask to go on.
pub(crate) fn hold_each_call(tell: impl Fn(Value) + Send + Sync + 'static) -> impl Fn(Order) + Send + Sync + 'static {
  let pauses = Pauses::new(tell);
  pauses.arm(true);
  crate::debug::set_debug_hook(Arc::clone(&pauses) as Arc<dyn DebugHook>);
  move |order| match order {
    Order::Step => pauses.step(),
    Order::Resume => pauses.resume(),
    // These are for the run.
    Order::Stop | Order::Interrupt => {},
  }
}

impl Pauses {
  #[must_use]
  pub(crate) fn new(tell: impl Fn(Value) + Send + Sync + 'static) -> Arc<Self> {
    Arc::new(Self {
      is_armed: AtomicBool::new(false),
      tell: Arc::new(tell),
      live: Mutex::default(),
      elsewhere: Mutex::default(),
    })
  }

  /// Whether tests stop before each call from now on.
  pub(crate) fn arm(&self, on: bool) {
    self.is_armed.store(on, Ordering::Release);
  }

  /// Do the call that the test stands before, and stop at the next.
  pub(crate) fn step(&self) {
    if let Some((debugger, _)) = &*self.live() {
      debugger.next();
    }
    self.pass_on(Order::Step);
  }

  pub(crate) fn resume(&self) {
    if let Some((debugger, _)) = &*self.live() {
      debugger.resume();
    }
    self.pass_on(Order::Resume);
  }

  fn pass_on(&self, order: Order) {
    let mut elsewhere = self.elsewhere.lock().unwrap_or_else(PoisonError::into_inner);
    if elsewhere.as_ref().is_some_and(|orders| orders.send(order).is_err()) {
      *elsewhere = None;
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
      (self.tell)(Value::Null);
    }
  }
}

#[async_trait::async_trait]
impl DebugHook for Pauses {
  fn is_armed(&self) -> bool {
    self.is_armed.load(Ordering::Acquire)
  }

  async fn test_starting(&self, test: DebugTest) {
    let DebugTest { test, debugger, .. } = test;
    let tell = Arc::clone(&self.tell);
    let told = debugger.clone();
    let listener = debugger.on_paused_state_changed(Arc::new(move || {
      let at = told.paused_details().map(|paused| {
        let location = &paused.location;
        let location = location.line.map(|line| json!({ "file": location.file, "line": line }));
        json!({ "test": test, "title": paused.title, "location": location })
      });
      tell(at.unwrap_or_default());
    }));
    debugger.request_pause();
    *self.live() = Some((debugger, listener));
  }

  async fn test_failed(&self, _test: DebugTest) {}

  async fn test_finished(&self) {
    self.let_go();
  }

  fn relay(&self, orders: UnboundedSender<Order>) -> Option<TellPaused> {
    *self.elsewhere.lock().unwrap_or_else(PoisonError::into_inner) = Some(orders);
    let tell = Arc::clone(&self.tell);
    Some(Box::new(move |at| tell(at)))
  }
}
