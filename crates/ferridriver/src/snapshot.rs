//! The page as an agent is shown it: all the text a person could read and all they could
//! act on, frames included, cut to a budget that says what it left out.
//!
//! `injected/pageView.ts` reads one document. This asks it of every frame that shows, puts
//! the answers together, and keeps the last view under a name to tell what changed since.

mod budget;
mod changes;
mod marks;

pub use marks::{of_address, of_page};

use std::fmt::Write as _;
use std::sync::Mutex;
use std::time::Duration;

use rustc_hash::FxHashMap;

use crate::content::PageScript;
use crate::error::{FerriError, Result};
use crate::frame::Frame;
use crate::page::Page;

const VIEW: PageScript = PageScript {
  object: "window.__fdView",
  part: "",
  source: include_str!("injected/dist/page-view.min.js"),
};

/// What a frame has to answer, so that one that hangs does not take the view with it.
const FRAME_TIMEOUT: Duration = Duration::from_secs(3);

/// Frames in frames, which a page could nest without end.
const MAX_FRAME_DEPTH: usize = 10;

/// Options of [`Page::snapshot_for_ai`].
#[derive(Debug, Clone, Default)]
pub struct SnapshotOptions {
  /// Only the element this finds, which may be a reference: `aria-ref=e12`.
  pub selector: Option<String>,
  /// Only what can be acted on, and the headings and landmarks it is in.
  pub interactive_only: bool,
  /// Levels of lines below the first. Unlimited when `None` or negative.
  pub depth: Option<i32>,
  /// The name this view is kept under, to tell what changed since the last one.
  pub track: Option<String>,
  /// Characters of the view to leave out before it starts.
  pub offset: Option<usize>,
  /// The character of the view to end before.
  pub end: Option<usize>,
  /// Characters to show at most.
  pub max_chars: Option<usize>,
  /// How long to wait for `selector`, in milliseconds.
  pub timeout: Option<u64>,
  /// How the view words the call that gets what it left out.
  pub asked_by: Caller,
}

/// Who reads a view, and so what they can call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Caller {
  /// `page.snapshotForAI({ offset: 100 })`
  #[default]
  Script,
  /// `snapshot(offset=100)`
  Tool,
}

/// Outcome of [`Page::snapshot_for_ai`].
#[derive(Debug, Clone)]
pub struct SnapshotForAI {
  /// The page's address, title and state, then the view.
  pub full: String,
  /// What changed since the last view under the same name. `None` when there was none,
  /// when nothing did, and when so much did that `full` is the shorter answer.
  pub incremental: Option<String>,
  /// Whether the last view under the same name was the same.
  pub unchanged: bool,
}

/// What a page's views are compared and numbered with.
#[derive(Default)]
pub(crate) struct SnapshotTracker {
  views: FxHashMap<String, Tracked>,
  /// By the number of the frame, which is 0 here for the main one in every document.
  frames: FxHashMap<u32, Seen>,
}

#[derive(Default)]
struct Seen {
  /// The document last viewed.
  url: Option<String>,
  /// The last reference given in any document. No other element gets one of those.
  last: u32,
}

struct Tracked {
  asked: Asked,
  text: String,
}

/// What makes two views comparable.
#[derive(Clone, PartialEq, Eq, Default)]
struct Asked {
  selector: Option<String>,
  interactive_only: bool,
  depth: Option<i32>,
  /// The frame is behind a dialog, where nothing can be acted on.
  inert: bool,
  /// What the marks of the view are known by. New for each, so not compared.
  secret: String,
}

impl Asked {
  fn depth_given(&self) -> String {
    self
      .depth
      .map_or_else(|| "undefined".to_owned(), |depth| depth.to_string())
  }

  fn inert_given(&self) -> &'static str {
    if self.inert { "true" } else { "false" }
  }
}

/// The view of one document, as `pageView.ts` answers.
#[derive(serde::Deserialize, Default)]
struct Document {
  #[serde(default)]
  title: String,
  /// Scrolled to, height of the page, height of the window.
  #[serde(default)]
  scroll: (i64, i64, i64),
  #[serde(default)]
  loading: bool,
  /// None of it can be seen.
  #[serde(default)]
  unseen: bool,
  /// The last reference given in it.
  #[serde(default)]
  last: u32,
  /// Lines left out for `depth` or `interactive_only`.
  #[serde(default)]
  left: usize,
  #[serde(default)]
  frames: Vec<Slot>,
  #[serde(default)]
  lines: String,
  /// The references in `lines`.
  #[serde(skip)]
  refs: Vec<String>,
}

/// An iframe in a view.
#[derive(serde::Deserialize, Clone)]
struct Slot {
  line: usize,
  depth: i32,
  /// Its place among the frames of its window, or -1.
  index: i64,
  #[serde(rename = "ref")]
  reference: String,
  inert: bool,
}

/// The view of a document with those of the frames in it.
struct Whole {
  document: Document,
  text: String,
  left: usize,
  /// The references in `text`, by the frame that gave them.
  refs: Vec<(Frame, Vec<String>)>,
}

impl Page {
  async fn read_whole(&self, options: &SnapshotOptions) -> Result<(Whole, Asked)> {
    let selector = options
      .selector
      .as_deref()
      .map(str::trim)
      .filter(|selector| !selector.is_empty());
    let asked = Asked {
      selector: selector.map(str::to_owned),
      interactive_only: options.interactive_only,
      depth: options.depth.filter(|depth| *depth >= 0),
      inert: false,
      secret: marks::secret(),
    };
    let call = |frame: &Frame, root: &str| {
      let (known, last) = self.numbering(frame);
      (
        take_call(root, frame, last, &asked, (&asked.depth_given(), asked.inert_given())),
        known,
      )
    };
    let (frame, answer) = if let Some(selector) = selector {
      let found = self.locator(selector);
      found
        .ask_page("snapshotForAI", options.timeout, &VIEW, |frame| call(frame, "root"))
        .await?
    } else {
      let frame = self.main_frame();
      let (call, known) = call(&frame, "null");
      let answer = crate::content::ask(&frame, None, &VIEW, &call, known).await?;
      (frame, answer)
    };
    let document = read(&answer, &frame, &asked)?;
    self.viewed(&frame, &document);
    let mut whole = self.with_frames(frame, document, asked.clone(), 0).await;
    if whole.text.is_empty() {
      nothing(&whole.document, &asked).clone_into(&mut whole.text);
    }
    Ok((whole, asked))
  }

  pub(crate) async fn view(&self, options: &SnapshotOptions) -> Result<SnapshotForAI> {
    let (whole, asked) = self.read_whole(options).await?;

    let url = self.url();
    let errors = self.console_errors();
    let mut full = header(&url, &whole.document, errors);
    let _ = match &asked.selector {
      Some(selector) => writeln!(full, "\n### Snapshot (selector: {selector})"),
      None => writeln!(full, "\n### Snapshot"),
    };
    full.push_str(&budget::cut(
      &whole.text,
      options.offset.unwrap_or(0),
      options.end,
      options.max_chars.unwrap_or(usize::MAX),
      &|offset, end| call_for(options, &asked, Some(offset), end),
    ));
    if whole.left > 0 {
      let plain = Asked {
        interactive_only: false,
        depth: None,
        ..asked.clone()
      };
      let what = if asked.interactive_only {
        "lines of text"
      } else {
        "lines"
      };
      let call = call_for(options, &plain, None, None);
      let _ = write!(full, "\n… {} {what} left out: {call}", whole.left);
    }

    let (incremental, unchanged) = match &options.track {
      Some(name) => self.compare(name, asked, whole.text),
      None => (None, false),
    };
    Ok(SnapshotForAI {
      full,
      incremental,
      unchanged,
    })
  }

  /// What `capture` answers while each thing in the window that can be acted on is framed
  /// and named by its reference, the one the page's views have. A frame that is gone by
  /// then, or does not answer, has no marks.
  ///
  /// # Errors
  ///
  /// Returns an error if the page cannot be viewed or `capture` fails.
  pub async fn with_refs_marked<T>(&self, capture: impl Future<Output = Result<T>>) -> Result<T> {
    let options = SnapshotOptions {
      interactive_only: true,
      ..Default::default()
    };
    let (whole, _) = self.read_whole(&options).await?;
    let drawing = whole.refs.iter().map(|(frame, given)| async move {
      let drawn = tokio::time::timeout(FRAME_TIMEOUT, self.mark_refs(frame, given)).await;
      if let Ok(Err(error)) = drawn {
        tracing::debug!(%error, frame = %frame.id(), "a frame without marks");
      }
    });
    futures::future::join_all(drawing).await;
    let captured = capture.await;
    let clearing = whole.refs.iter().map(|(frame, _)| async move {
      let _ = tokio::time::timeout(FRAME_TIMEOUT, self.apply_highlights_in(&frame.id())).await;
    });
    futures::future::join_all(clearing).await;
    captured
  }

  async fn mark_refs(&self, frame: &Frame, given: &[String]) -> Result<()> {
    let call = format!("inWindow({})", serde_json::json!(given));
    let shown = crate::content::ask(frame, None, &VIEW, &call, true).await?;
    let marks: Vec<(String, Option<String>)> = shown
      .split(',')
      .filter(|reference| given.iter().any(|one| one == reference))
      .map(|reference| {
        (
          format!("aria-ref={reference} >> internal:describe=\"{reference}\""),
          None,
        )
      })
      .collect();
    if marks.is_empty() {
      return Ok(());
    }
    crate::selectors::set_highlights(self.inner(), &marks, frame.child_id().as_deref()).await?;
    // A frame that is scrolled out of sight is not drawn.
    let drawn = "() => new Promise(done => { setTimeout(() => done(true), 500); \
                 requestAnimationFrame(() => requestAnimationFrame(() => done(true))); })";
    let drawn = frame.evaluate_serialized(drawn, crate::protocol::SerializedArgument::default(), Some(true));
    drawn.await.map(drop)
  }

  /// Keep `text` under `name`: what changed since the last one, and whether nothing did.
  fn compare(&self, name: &str, asked: Asked, text: String) -> (Option<String>, bool) {
    let asked = Asked {
      secret: String::new(),
      ..asked
    };
    let mut tracker = lock(self.snapshot_tracker());
    let last = tracker.views.get(name).filter(|last| last.asked == asked);
    let (changes, unchanged) = match last {
      Some(last) if last.text == text => (None, true),
      Some(last) => (changes::between(&last.text, &text), false),
      None => (None, false),
    };
    tracker.views.insert(name.to_owned(), Tracked { asked, text });
    (changes, unchanged)
  }

  /// Errors on the console and uncaught ones, since the page was opened.
  fn console_errors(&self) -> usize {
    let messages = self.console_messages(crate::observed::ObservedFilter::SinceNavigation);
    let logged = messages.iter().filter(|message| message.type_str() == "error").count();
    logged + self.page_errors(crate::observed::ObservedFilter::SinceNavigation).len()
  }

  /// Whether the document in `frame` was viewed before, and the last reference given in it.
  fn numbering(&self, frame: &Frame) -> (bool, u32) {
    let tracker = lock(self.snapshot_tracker());
    let seen = tracker.frames.get(&number_of(frame));
    seen.map_or((false, 0), |seen| {
      (seen.url.as_deref() == Some(&frame.url()), seen.last)
    })
  }

  fn viewed(&self, frame: &Frame, document: &Document) {
    self.gave_refs(frame, document.last);
    let mut tracker = lock(self.snapshot_tracker());
    tracker.frames.entry(number_of(frame)).or_default().url = Some(frame.url());
  }

  /// Note that references up to `last` were given in `frame`.
  pub(crate) fn gave_refs(&self, frame: &Frame, last: u32) {
    let mut tracker = lock(self.snapshot_tracker());
    let seen = tracker.frames.entry(number_of(frame)).or_default();
    seen.last = seen.last.max(last);
  }

  /// `document` with the views of its frames put where its iframes are.
  fn with_frames(
    &self,
    frame: Frame,
    document: Document,
    asked: Asked,
    level: usize,
  ) -> futures::future::BoxFuture<'_, Whole> {
    Box::pin(async move {
      let mut left = document.left;
      let mut refs = vec![(frame.clone(), document.refs.clone())];
      if document.frames.is_empty() {
        let text = document.lines.clone();
        return Whole {
          document,
          text,
          left,
          refs,
        };
      }
      let mut inside = if level < MAX_FRAME_DEPTH {
        self.frames_of(&frame, &document.frames, &asked, level).await
      } else {
        FxHashMap::default()
      };
      let mut text = String::with_capacity(document.lines.len());
      let mut slots = document.frames.iter().enumerate().peekable();
      for (at, line) in document.lines.lines().enumerate() {
        if at > 0 {
          text.push('\n');
        }
        text.push_str(line);
        let Some((number, slot)) = slots.next_if(|(_, slot)| slot.line == at) else {
          continue;
        };
        if asked.depth.is_some_and(|depth| slot.depth >= depth) {
          left += 1;
          text.push_str(" [not opened at this depth]");
          continue;
        }
        let opened = inside
          .remove(&number)
          .unwrap_or_else(|| Opened::unread(None, format!("it is {MAX_FRAME_DEPTH} frames deep")));
        if let Some(origin) = opened.frame.as_ref().and_then(|child| foreign_origin(&frame, child)) {
          let _ = write!(text, " [from {origin}]");
        }
        match opened.view {
          Err(reason) => {
            let _ = write!(text, " [ref={}]: cannot be read, {reason}", slot.reference);
          },
          Ok(view) if view.text.is_empty() => {
            left += view.left;
            let _ = write!(text, ": {}", nothing(&view.document, &asked));
          },
          Ok(view) => {
            left += view.left;
            refs.extend(view.refs);
            let indent = "  ".repeat(usize::try_from(slot.depth).unwrap_or(0) + 1);
            text.push(':');
            for line in view.text.lines() {
              let _ = write!(text, "\n{indent}{line}");
            }
          },
        }
      }
      Whole {
        document,
        text,
        left,
        refs,
      }
    })
  }

  /// The views of the frames of `parent` that `slots` shows, all asked at once.
  async fn frames_of(
    &self,
    parent: &Frame,
    slots: &[Slot],
    asked: &Asked,
    level: usize,
  ) -> FxHashMap<usize, Opened<Whole>> {
    let open = |slot: &&Slot| asked.depth.is_none_or(|depth| slot.depth < depth);
    let below = |slot: &Slot| asked.depth.map(|depth| depth - slot.depth - 1);
    let asked_of: serde_json::Map<String, serde_json::Value> = slots
      .iter()
      .filter(open)
      .filter(|slot| slot.index >= 0)
      .map(|slot| (slot.index.to_string(), serde_json::json!([below(slot), slot.inert])))
      .collect();
    let mut found = if asked_of.is_empty() {
      FxHashMap::default()
    } else {
      self.by_place(parent, &serde_json::Value::Object(asked_of), asked).await
    };
    let opening = slots
      .iter()
      .enumerate()
      .filter(|(_, slot)| open(slot))
      .map(|(number, slot)| {
        let placed = found.remove(&slot.index);
        async move {
          let inner = Asked {
            selector: None,
            depth: below(slot),
            inert: slot.inert,
            ..asked.clone()
          };
          let opened = if let Some((child, document)) = placed {
            Opened {
              frame: Some(child),
              view: Ok(document),
            }
          } else {
            let by_element = tokio::time::timeout(FRAME_TIMEOUT, self.by_element(parent, slot, &inner));
            by_element.await.unwrap_or_else(|_| {
              let waited = FRAME_TIMEOUT.as_secs();
              Opened::unread(None, format!("it did not answer in {waited} s"))
            })
          };
          let whole = match (opened.frame, opened.view) {
            (Some(child), Ok(document)) => {
              self.viewed(&child, &document);
              let view = Ok(self.with_frames(child.clone(), document, inner, level + 1).await);
              Opened {
                frame: Some(child),
                view,
              }
            },
            (frame, Err(reason)) => Opened::unread(frame, reason),
            (None, Ok(_)) => Opened::unread(None, "the browser does not tell which frame it is".to_owned()),
          };
          (number, whole)
        }
      });
    futures::future::join_all(opening).await.into_iter().collect()
  }

  /// The documents of the frames of `parent` by their place in its window, of those whose
  /// place is in `asked_of`, each with its depth and whether it is inert. A frame knows its
  /// own place, and which element that is the view of the window said, so that none has to
  /// be looked up by its element.
  async fn by_place(
    &self,
    parent: &Frame,
    asked_of: &serde_json::Value,
    asked: &Asked,
  ) -> FxHashMap<i64, (Frame, Document)> {
    let place = format!(
      "let at = parent.length; while (--at >= 0 && parent[at] !== window); const asked = {asked_of}; \
       if (!(at in asked)) return '' + at; const [depth, inert] = asked[at];"
    );
    let asking = parent.child_frames().into_iter().map(|child| {
      let place = &place;
      async move {
        let (known, last) = self.numbering(&child);
        let call = take_call("null", &child, last, asked, ("depth ?? undefined", "inert"));
        let answering = async {
          if known {
            let there = format!(
              "(() => {{ {place} return at + '\\n' + ({}); }})()",
              VIEW.if_there(&call)
            );
            let answer = child.evaluate_expression(&there).await;
            let missed = matches!(&answer, Ok(Some(serde_json::Value::String(answer))) if answer.ends_with("\nnull"));
            if !missed {
              return placed(answer, &child, asked);
            }
          }
          let put = VIEW.put();
          let putting = format!(
            "(() => {{ {place} {put} return at + '\\n' + {}.{call}; }})()",
            VIEW.object
          );
          placed(child.evaluate_expression(&putting).await, &child, asked)
        };
        let answer = tokio::time::timeout(FRAME_TIMEOUT, answering).await.ok().flatten();
        answer.map(|(at, document)| (at, (child, document)))
      }
    });
    futures::future::join_all(asking).await.into_iter().flatten().collect()
  }

  /// The document of a frame that is found by its element: one in a shadow tree, which has
  /// no place among the frames of its window, and one that did not tell its place.
  async fn by_element(&self, parent: &Frame, slot: &Slot, asked: &Asked) -> Opened<Document> {
    let of_element = async {
      let element = format!("window.__fdRefs.given.get({})", serde_json::json!(slot.reference));
      let element = self
        .inner()
        .evaluate_to_element(&element, parent.child_id().as_deref())
        .await?;
      let element = crate::element_handle::ElementHandle::from_any_element(self.clone(), element).await?;
      let child = element.content_frame().await;
      let _ = element.dispose().await;
      child
    };
    let child = match of_element.await {
      Ok(Some(child)) => child,
      Ok(None) => return Opened::unread(None, "the browser does not open it".to_owned()),
      Err(error) => return Opened::unread(None, first_line(&error)),
    };
    let (known, last) = self.numbering(&child);
    let call = take_call("null", &child, last, asked, (&asked.depth_given(), asked.inert_given()));
    let answer = crate::content::ask(&child, None, &VIEW, &call, known).await;
    match answer.and_then(|answer| read(&answer, &child, asked)) {
      Ok(document) => Opened {
        frame: Some(child),
        view: Ok(document),
      },
      Err(error) => Opened::unread(Some(child), first_line(&error)),
    }
  }
}

/// A frame, and its view or why there is none.
struct Opened<T> {
  frame: Option<Frame>,
  view: std::result::Result<T, String>,
}

impl<T> Opened<T> {
  fn unread(frame: Option<Frame>, reason: String) -> Self {
    Self {
      frame,
      view: Err(reason),
    }
  }
}

/// The place a frame told and its document, if it was asked for that.
fn placed(answer: Result<Option<serde_json::Value>>, frame: &Frame, asked: &Asked) -> Option<(i64, Document)> {
  let Ok(Some(serde_json::Value::String(answer))) = answer else {
    return None;
  };
  let (at, document) = answer.split_once('\n')?;
  Some((at.parse().ok()?, read(document, frame, asked).ok()?))
}

fn lock(tracker: &Mutex<SnapshotTracker>) -> std::sync::MutexGuard<'_, SnapshotTracker> {
  tracker.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn first_line(error: &FerriError) -> String {
  marks::of_page(error.to_string().lines().next().unwrap_or_default())
}

/// What the page answered, with nothing in it that passes for what the view says.
fn read(answer: &str, frame: &Frame, asked: &Asked) -> Result<Document> {
  let prefix = prefix_of(frame);
  let mut document: Document = serde_json::from_str(answer)?;
  (document.lines, document.refs) = marks::settle(&document.lines, &asked.secret, &prefix);
  document.title = marks::of_page(&document.title);
  document.frames.retain(|slot| marks::is_ref(&slot.reference, &prefix));
  Ok(document)
}

/// What the references of `frame` start with.
fn prefix_of(frame: &Frame) -> String {
  match number_of(frame) {
    0 => String::new(),
    number => format!("f{number}"),
  }
}

/// The call of `pageView.ts` in `frame`. `depth` and `inert` are expressions.
fn take_call(root: &str, frame: &Frame, last: u32, asked: &Asked, (depth, inert): (&str, &str)) -> String {
  let prefix = prefix_of(frame);
  format!(
    "take({root}, {{ controls: {}, depth: {depth}, inert: {inert}, prefix: '{prefix}', after: {last}, secret: '{}' }})",
    asked.interactive_only, asked.secret
  )
}

/// The number in the references of a frame. Those of the main one have none.
fn number_of(frame: &Frame) -> u32 {
  if frame.is_main_frame() { 0 } else { frame.seq() }
}

/// Where the document of `child` is from, unless `parent` is from there too.
fn foreign_origin(parent: &Frame, child: &Frame) -> Option<String> {
  let origin = |frame: &Frame| url::Url::parse(&frame.url()).ok().map(|url| url.origin());
  let (of_parent, of_child) = (origin(parent)?, origin(child)?);
  (of_child.is_tuple() && of_parent != of_child).then(|| of_child.ascii_serialization())
}

/// What a view says that has no lines.
fn nothing(document: &Document, asked: &Asked) -> &'static str {
  if document.loading {
    "(still loading)"
  } else if document.unseen {
    "(not visible)"
  } else if asked.interactive_only && document.left > 0 {
    "(nothing to act on)"
  } else {
    "(empty)"
  }
}

/// The most characters shown of a `data:` URL, which holds the whole page.
const LONGEST_DATA_URL: usize = 200;

fn header(url: &str, document: &Document, errors: usize) -> String {
  let mut header = match url.char_indices().nth(LONGEST_DATA_URL) {
    Some((end, _)) if url.starts_with("data:") => {
      let more = url.chars().count() - LONGEST_DATA_URL;
      format!(
        "### Page\n- URL: {}… ({more} more characters)\n",
        marks::of_address(url.split_at(end).0)
      )
    },
    _ => format!("### Page\n- URL: {}\n", marks::of_address(url)),
  };
  if !document.title.is_empty() {
    let _ = writeln!(header, "- Title: {}", document.title);
  }
  if errors > 0 {
    let _ = writeln!(
      header,
      "- Console: {errors} error{}",
      if errors == 1 { "" } else { "s" }
    );
  }
  let (scrolled, height, window) = document.scroll;
  if height > window {
    let _ = writeln!(header, "- Scroll: {scrolled}/{height}px (viewport: {window}px)");
  }
  header
}

/// The call that gets a part of this view, as the one who reads it can make it.
fn call_for(options: &SnapshotOptions, asked: &Asked, offset: Option<usize>, end: Option<usize>) -> String {
  let (name, colon) = match options.asked_by {
    Caller::Script => ("page.snapshotForAI", ": "),
    Caller::Tool => ("snapshot", "="),
  };
  let mut given = Vec::new();
  let mut give = |script: &str, tool: &str, value: String| {
    let key = if options.asked_by == Caller::Script {
      script
    } else {
      tool
    };
    given.push(format!("{key}{colon}{value}"));
  };
  if let Some(selector) = &asked.selector {
    give("selector", "selector", serde_json::json!(selector).to_string());
  }
  if asked.interactive_only {
    give("interactiveOnly", "interactive_only", "true".to_owned());
  }
  if let Some(depth) = asked.depth {
    give("depth", "depth", depth.to_string());
  }
  if let Some(offset) = offset {
    give("offset", "offset", offset.to_string());
  }
  if let Some(end) = end {
    give("end", "end", end.to_string());
  }
  let given = given.join(", ");
  match options.asked_by {
    Caller::Script if !given.is_empty() => format!("{name}({{ {given} }})"),
    _ => format!("{name}({given})"),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn asked(selector: Option<&str>) -> Asked {
    Asked {
      selector: selector.map(str::to_owned),
      interactive_only: true,
      depth: Some(3),
      inert: false,
      secret: String::new(),
    }
  }

  #[test]
  fn a_call_is_worded_for_who_makes_it() {
    let tool = SnapshotOptions {
      asked_by: Caller::Tool,
      ..Default::default()
    };
    assert_eq!(
      call_for(&tool, &asked(Some("#a \"b\"")), Some(120), None),
      r##"snapshot(selector="#a \"b\"", interactive_only=true, depth=3, offset=120)"##
    );
    assert_eq!(
      call_for(&SnapshotOptions::default(), &asked(None), Some(120), Some(150)),
      "page.snapshotForAI({ interactiveOnly: true, depth: 3, offset: 120, end: 150 })"
    );
    let plain = Asked {
      interactive_only: false,
      depth: None,
      ..asked(None)
    };
    assert_eq!(
      call_for(&SnapshotOptions::default(), &plain, None, None),
      "page.snapshotForAI()"
    );
  }

  #[test]
  fn the_header_says_only_what_there_is_to_say() {
    let short = Document {
      scroll: (0, 720, 720),
      ..Default::default()
    };
    assert_eq!(header("about:blank", &short, 0), "### Page\n- URL: about:blank\n");
    let long = Document {
      title: "Orders".to_owned(),
      scroll: (100, 3000, 720),
      ..Default::default()
    };
    assert_eq!(
      header("https://example.com/", &long, 1),
      "### Page\n- URL: https://example.com/\n- Title: Orders\n- Console: 1 error\n- Scroll: 100/3000px (viewport: 720px)\n"
    );
  }

  #[test]
  fn a_page_in_its_url_is_not_shown_twice() {
    let url = format!("data:text/html,{}", "a".repeat(1000));
    let shown = header(&url, &Document::default(), 0);
    assert_eq!(
      shown,
      format!(
        "### Page\n- URL: data:text/html,{}… (815 more characters)\n",
        "a".repeat(185)
      )
    );
    let long = format!("https://example.com/?q={}", "a".repeat(1000));
    assert!(header(&long, &Document::default(), 0).contains(&long));
  }

  #[test]
  fn the_address_cannot_have_a_mark() {
    let shown = header("https://example.com/#[ref=e1]", &Document::default(), 0);
    assert_eq!(shown, "### Page\n- URL: https://example.com/#%5Bref=e1]\n");
  }

  #[test]
  fn an_empty_view_says_why() {
    let view = |loading, unseen, left| Document {
      loading,
      unseen,
      left,
      ..Default::default()
    };
    assert_eq!(nothing(&view(true, false, 0), &asked(None)), "(still loading)");
    assert_eq!(nothing(&view(false, true, 0), &asked(None)), "(not visible)");
    assert_eq!(nothing(&view(false, false, 4), &asked(None)), "(nothing to act on)");
    assert_eq!(nothing(&view(false, false, 0), &asked(None)), "(empty)");
  }
}
