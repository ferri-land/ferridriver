//! The mounted HUD as core sees it: something to get out of the way of input and captures.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use ferridriver::backend::AnyPage;
use ferridriver::extension::PageOverlay;
use ferridriver::page::Page;
use ferridriver::private_world::PrivateWorld;
use futures::future::BoxFuture;
use rustc_hash::{FxHashMap, FxHashSet};

use super::now_ms;

/// How long the HUD lets input through while some is under way, should nobody be left to end it.
const HOLD_MS: u64 = 30_000;
/// A hold this old is made anew.
const HOLD_AGAIN: Duration = Duration::from_secs(10);
/// Input that follows within this time needs no further notice.
const BURST: Duration = Duration::from_millis(300);
/// How long the HUD goes on letting input through once a burst is over.
const AFTERWARDS_MS: u64 = 600;

type Tell = Box<dyn Fn(u64) -> BoxFuture<'static, ()> + Send + Sync>;

/// Has the HUD let input through for as long as some is under way. The HUD turns a person's
/// clicks into pins; what ferridriver sends is a script's or an agent's, arrives just as trusted,
/// and is meant for the page. However slow the machine, none of it may come after the HUD has
/// stopped to let it through.
struct RightOfWay {
  /// Have the HUD let input through for so many milliseconds from now.
  tell: Tell,
  held_since: tokio::sync::Mutex<Option<Instant>>,
  under_way: AtomicUsize,
  /// Counts the inputs, to tell whether one came after another.
  begun: AtomicU64,
}

impl RightOfWay {
  fn new(tell: Tell) -> Arc<Self> {
    Arc::new(Self {
      tell,
      held_since: tokio::sync::Mutex::default(),
      under_way: AtomicUsize::new(0),
      begun: AtomicU64::new(0),
    })
  }

  fn begin(&self) -> BoxFuture<'_, ()> {
    self.begun.fetch_add(1, Ordering::AcqRel);
    self.under_way.fetch_add(1, Ordering::AcqRel);
    Box::pin(async {
      let mut held_since = self.held_since.lock().await;
      if held_since.is_none_or(|since| since.elapsed() > HOLD_AGAIN) {
        let since = Instant::now();
        (self.tell)(HOLD_MS).await;
        *held_since = Some(since);
      }
    })
  }

  fn end(self: &Arc<Self>) {
    if self.under_way.fetch_sub(1, Ordering::AcqRel) != 1 {
      return;
    }
    let begun = self.begun.load(Ordering::Acquire);
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
      return;
    };
    let way = Arc::clone(self);
    runtime.spawn(async move {
      tokio::time::sleep(BURST).await;
      let mut held_since = way.held_since.lock().await;
      if way.begun.load(Ordering::Acquire) == begun && held_since.take().is_some() {
        (way.tell)(AFTERWARDS_MS).await;
      }
    });
  }

  /// A HUD was mounted, which knows nothing of the input that is under way.
  async fn mounted(&self) {
    let held_since = self.held_since.lock().await;
    if held_since.is_some() {
      (self.tell)(HOLD_MS).await;
    }
  }
}

pub(crate) struct HudOverlay {
  /// Weak: the page holds the overlay.
  page: ferridriver::page::WeakPage,
  /// `backendNodeId`s of the HUD's host elements, by frame.
  hosts: RwLock<FxHashMap<String, i64>>,
  active: Arc<AtomicBool>,
  hide_depth: AtomicUsize,
  way: Arc<RightOfWay>,
}

impl HudOverlay {
  pub(crate) fn new(page: &Page) -> Self {
    let active = Arc::new(AtomicBool::new(false));
    let (weak, takes_input) = (page.downgrade(), Arc::clone(&active));
    let way = RightOfWay::new(Box::new(move |ms| {
      let (page, takes_input) = (weak.clone(), Arc::clone(&takes_input));
      Box::pin(async move {
        if takes_input.load(Ordering::Acquire) {
          call(&page, &format!("yieldInput({ms})")).await;
        }
      })
    }));
    Self {
      page: page.downgrade(),
      hosts: RwLock::default(),
      active,
      hide_depth: AtomicUsize::new(0),
      way,
    }
  }

  pub(crate) fn set_active(&self, active: bool) {
    self.active.store(active, Ordering::Release);
  }

  /// Note the HUD of a frame, for snapshots that are not taken by a script to leave it out.
  pub(crate) async fn host_mounted(&self, world: &PrivateWorld, frame: &str) {
    let host = "globalThis.__fdAnnotateCtrl?.getHostElement()";
    if let Ok(Some(host)) = world.hold(Some(frame), host).await
      && let Ok(Some(id)) = world.backend_node_id(&host).await
    {
      let mut hosts = self.hosts.write().unwrap_or_else(PoisonError::into_inner);
      hosts.insert(frame.to_owned(), id);
    }
    self.way.mounted().await;
  }
}

async fn call(page: &ferridriver::page::WeakPage, method: &str) {
  if let Some(page) = page.upgrade()
    && let Ok(world) = PrivateWorld::of(&page).await
  {
    let call = format!("globalThis.__fdAnnotateCtrl && globalThis.__fdAnnotateCtrl.{method}");
    world.evaluate_everywhere(&call, None).await;
  }
}

impl PageOverlay for HudOverlay {
  fn before_input(&self) -> BoxFuture<'_, ()> {
    self.way.begin()
  }

  fn after_input(&self) {
    self.way.end();
  }

  fn before_capture(&self) -> BoxFuture<'_, ()> {
    Box::pin(async move {
      if self.hide_depth.fetch_add(1, Ordering::AcqRel) == 0 {
        call(&self.page, "setCaptureHidden(true)").await;
      }
    })
  }

  fn after_capture(&self) -> BoxFuture<'_, ()> {
    Box::pin(async move {
      if self.hide_depth.fetch_sub(1, Ordering::AcqRel) == 1 {
        call(&self.page, "setCaptureHidden(false)").await;
      }
    })
  }

  fn host_nodes(&self) -> FxHashSet<i64> {
    let hosts = self.hosts.read().unwrap_or_else(PoisonError::into_inner);
    hosts.values().copied().collect()
  }
}

/// Keep the HUD another process may have on `page` out of the way of this one's input and
/// pictures, as `ferridriver annotate` has one on the window an MCP server attaches to. It costs a
/// round trip per picture and per burst of input, so call it only for a browser this process did
/// not launch. Calling it again costs nothing.
pub fn heed_other_huds(page: &AnyPage) {
  ForeignHud::heed(page);
}

/// The HUD another process may have on the page, as `ferridriver annotate` has on the window an
/// MCP server attaches to. It is told through an attribute of the document what this process's
/// own HUD is told directly.
pub(crate) struct ForeignHud {
  page: AnyPage,
  hide_depth: AtomicUsize,
  way: Arc<RightOfWay>,
}

impl ForeignHud {
  /// Heed other processes' HUDs on `page`, unless this process has one there.
  fn heed(page: &AnyPage) {
    let extensions = page.shared().extensions();
    if extensions.overlay().is_none() {
      let told = page.clone();
      let way = RightOfWay::new(Box::new(move |ms| {
        let page = told.clone();
        Box::pin(async move {
          let statement = format!("root.setAttribute('data-fd-yield', '{}:{ms}');", now_ms());
          tell(&page, &statement).await;
        })
      }));
      extensions.set_overlay(Arc::new(Self {
        page: page.clone(),
        hide_depth: AtomicUsize::new(0),
        way,
      }));
    }
  }
}

/// Run `statement` on the `root` of each document that has another process's HUD.
async fn tell(page: &AnyPage, statement: &str) {
  let expression = format!(
    "(() => {{
      const tell = (doc) => {{
        const root = doc.documentElement;
        if (doc.querySelector('[data-fd-internal]')) {{ {statement} }}
        for (const frame of doc.querySelectorAll('iframe')) if (frame.contentDocument) tell(frame.contentDocument);
      }};
      tell(document);
    }})()"
  );
  let _ = page.evaluate(&expression).await;
}

impl PageOverlay for ForeignHud {
  fn before_input(&self) -> BoxFuture<'_, ()> {
    self.way.begin()
  }

  fn after_input(&self) {
    self.way.end();
  }

  fn before_capture(&self) -> BoxFuture<'_, ()> {
    Box::pin(async move {
      if self.hide_depth.fetch_add(1, Ordering::AcqRel) == 0 {
        tell(&self.page, "root.setAttribute('data-fd-capture', '');").await;
      }
    })
  }

  fn after_capture(&self) -> BoxFuture<'_, ()> {
    Box::pin(async move {
      if self.hide_depth.fetch_sub(1, Ordering::AcqRel) == 1 {
        tell(&self.page, "root.removeAttribute('data-fd-capture');").await;
      }
    })
  }

  fn host_nodes(&self) -> FxHashSet<i64> {
    FxHashSet::default()
  }
}
