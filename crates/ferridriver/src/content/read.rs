//! The methods of a page, a frame and a locator that read what is there.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::collect::{ExtractedImage, ExtractedLink};
use super::markdown::LinkStyle;
use super::metadata::{self, Metadata};
use super::spec::ExtractSpec;
use super::table::ExtractedTable;
use super::{PageText, RenderOptions};
use crate::action::Action;
use crate::backend::AnyElement;
use crate::error::{FerriError, Result};
use crate::frame::Frame;
use crate::locator::Locator;
use crate::page::Page;

const PAGE_CONTENT_JS: &str = include_str!("../injected/dist/page-content.min.js");

/// How deep documents of other origins are followed into each other.
const MAX_FRAME_DEPTH: usize = 4;
/// Text beyond this is not read, however much is asked for, so a page cannot fill the
/// memory of who reads it.
const MOST_CHARS: usize = 64 * 1024 * 1024;
/// White space and marks that are read and not written, for a budget to allow for.
const SLACK_CHARS: usize = 4096;

const DEFAULT_MAX_TABLES: usize = 100;
const DEFAULT_MAX_TABLE_ROWS: usize = 10_000;
const DEFAULT_PAGES: usize = 10;

/// Options of `page.markdown()`, `frame.markdown()` and `locator.markdown()`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MarkdownOptions {
  /// Only what the page is about, without menus, footers, banners and comments.
  pub main: Option<bool>,
  /// How links are written: inline unless told otherwise.
  pub links: Option<LinkStyle>,
  /// Whether images are written. They are.
  pub images: Option<bool>,
  /// Whether the documents of iframes are read too. They are, but with `main` only
  /// those of the page's own origin.
  pub frames: Option<bool>,
  /// Whether the bodies of closed `<details>` are read, which nobody sees until they
  /// open them. They are not.
  pub collapsed: Option<bool>,
  /// Characters after which the output ends, at the end of a block, with a line that
  /// says so.
  pub max_chars: Option<usize>,
  /// For a locator, how long to wait for its element, in milliseconds.
  pub timeout: Option<u64>,
}

/// One thing [`Page::extract_structured`] can answer with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Section {
  /// The page as Markdown.
  Markdown,
  /// The page as plain text.
  Text,
  /// The links on it.
  Links,
  /// The images on it.
  Images,
  /// Its tables.
  Tables,
  /// What it says about itself: `<meta>`, `OpenGraph`, JSON-LD, microdata, feeds.
  Metadata,
  /// Its forms and their fields.
  Forms,
  /// The page as [`Page::snapshot_for_ai`] shows it.
  Aria,
}

/// Options of `page.extractStructured()`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StructuredOptions {
  /// What to answer with: metadata, tables and Markdown unless told otherwise.
  pub include: Option<Vec<Section>>,
  /// Only this element, by any selector a locator takes.
  pub selector: Option<String>,
  /// Only what the page is about.
  pub main: Option<bool>,
  /// How links are written in Markdown.
  pub links: Option<LinkStyle>,
  /// Whether images are written in Markdown.
  pub images: Option<bool>,
  /// Whether the documents of iframes are read too.
  pub frames: Option<bool>,
  /// Whether the bodies of closed `<details>` are read.
  pub collapsed: Option<bool>,
  /// Characters of Markdown, of text and of the page's view, each.
  pub max_chars: Option<usize>,
  /// How many tables at most.
  pub max_tables: Option<usize>,
  /// How many rows of each table at most.
  pub max_table_rows: Option<usize>,
  /// A JSON Schema that the answer is checked against.
  pub schema: Option<serde_json::Value>,
  /// How long to wait for `selector`, in milliseconds.
  pub timeout: Option<u64>,
}

/// Options of `page.extract()`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ExtractOptions {
  /// The link or button that leads to the next page. Lists go on over the pages, and
  /// everything else is the first page's.
  pub next: Option<String>,
  /// How many pages at most: 10 unless told otherwise.
  pub pages: Option<usize>,
  /// How long to wait for a locator's element or for a next page, in milliseconds.
  pub timeout: Option<u64>,
}

/// What [`Page::extract_structured`] answers with. A section that was not asked for is
/// missing or empty.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StructuredExtraction {
  /// The page's address.
  pub url: String,
  /// The document's title.
  pub title: String,
  #[serde(flatten)]
  pub metadata: Metadata,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub tables: Option<Vec<ExtractedTable>>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub links: Option<Vec<ExtractedLink>>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub images: Option<Vec<ExtractedImage>>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub forms: Option<Vec<ExtractedForm>>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub markdown: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub text: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub aria_summary: Option<String>,
  /// The Markdown or the text ends before the page does.
  #[serde(skip_serializing_if = "std::ops::Not::not")]
  pub truncated: bool,
  /// Whether all of this satisfies the schema, when one was given.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub schema_valid: Option<bool>,
  /// Where it does not.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub schema_errors: Vec<String>,
}

/// A form of the page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ExtractedForm {
  #[serde(skip_serializing_if = "Option::is_none")]
  pub name: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub label: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub action: Option<String>,
  pub method: String,
  pub fields: Vec<FormField>,
}

/// A field of a form. What is in a password or a hidden field is never told.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FormField {
  #[serde(skip_serializing_if = "Option::is_none")]
  pub name: Option<String>,
  #[serde(rename = "type")]
  pub kind: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub label: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub value: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub checked: Option<bool>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub placeholder: Option<String>,
  #[serde(skip_serializing_if = "std::ops::Not::not")]
  pub required: bool,
  #[serde(skip_serializing_if = "std::ops::Not::not")]
  pub disabled: bool,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub options: Option<Vec<FormChoice>>,
}

/// A choice of a `<select>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormChoice {
  pub value: String,
  pub label: String,
}

// ─── One visit of a document ────────────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize)]
struct Asked {
  #[serde(skip_serializing_if = "Option::is_none")]
  capture: Option<Capture>,
  metadata: bool,
  forms: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
struct Capture {
  hints: bool,
  collapsed: bool,
  #[serde(serialize_with = "Frames::for_the_script")]
  frames: Frames,
  limit: usize,
}

/// Which iframes are read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Frames {
  #[default]
  None,
  /// Those the script reaches itself.
  OwnOrigin,
  All,
}

impl Frames {
  #[expect(clippy::trivially_copy_pass_by_ref, reason = "serde hands a field by reference")]
  fn for_the_script<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_bool(*self != Self::None)
  }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Head {
  metadata: Option<metadata::Raw>,
  forms: Option<Vec<ExtractedForm>>,
}

impl MarkdownOptions {
  fn capture(&self) -> Capture {
    let main = self.main.unwrap_or(false);
    Capture {
      hints: main,
      collapsed: self.collapsed.unwrap_or(false),
      frames: match (self.frames, main) {
        (Some(false), _) => Frames::None,
        (None, true) => Frames::OwnOrigin,
        (Some(true), _) | (None, false) => Frames::All,
      },
      // The main content can be anywhere, so all of the page has to be read for it.
      limit: self
        .max_chars
        .filter(|_| !main)
        .map_or(MOST_CHARS, |most| most.saturating_add(SLACK_CHARS).min(MOST_CHARS)),
    }
  }

  fn rendering(&self) -> RenderOptions {
    RenderOptions {
      main: self.main.unwrap_or(false),
      links: self.links.unwrap_or_default(),
      without_images: self.images == Some(false),
      max_chars: self.max_chars,
    }
  }
}

/// A script that answers questions about a document, and is put there with the first one.
pub(crate) struct PageScript {
  /// What answers, and the part of it by which the script is known to be there.
  pub(crate) object: &'static str,
  pub(crate) part: &'static str,
  pub(crate) source: &'static str,
}

pub(crate) const CONTENT: PageScript = PageScript {
  object: "window.__fdContent",
  part: "",
  source: PAGE_CONTENT_JS,
};

impl PageScript {
  /// The statement that puts the script where it is not yet.
  pub(crate) fn put(&self) -> String {
    format!(
      "if (!({}{} instanceof Object)) {{ {} }}",
      self.object, self.part, self.source
    )
  }

  /// The call, where the script is there already.
  pub(crate) fn if_there(&self, call: &str) -> String {
    format!("{0}{1} instanceof Object ? {0}.{call} : null", self.object, self.part)
  }

  fn putting(&self, call: &str) -> String {
    format!("{}\nreturn {}.{call};", self.put(), self.object)
  }
}

/// Ask `script` in `frame` about the document, or about the element `root` is there.
/// `known` is whether the script was put in this document before, as far as the caller
/// knows: then it is sent again only if it is missed.
pub(crate) async fn ask(
  frame: &Frame,
  root: Option<&AnyElement>,
  script: &PageScript,
  call: &str,
  known: bool,
) -> Result<String> {
  if known {
    let answer = evaluate(frame, root, &format!("return {};", script.if_there(call))).await?;
    if let Some(serde_json::Value::String(answer)) = answer {
      return Ok(answer);
    }
  }
  match evaluate(frame, root, &script.putting(call)).await? {
    Some(serde_json::Value::String(answer)) => Ok(answer),
    _ => Err(FerriError::protocol("content", "the page gave no answer")),
  }
}

async fn evaluate(frame: &Frame, root: Option<&AnyElement>, body: &str) -> Result<Option<serde_json::Value>> {
  match root {
    Some(element) => {
      element
        .call_js_fn_value(&format!("function() {{ const root = this; {body} }}"))
        .await
    },
    None => {
      frame
        .evaluate_expression(&format!("(() => {{ const root = null; {body} }})()"))
        .await
    },
  }
}

/// Everything asked of one document in one round trip, and one more for each document
/// of another origin in it.
async fn read(frame: &Frame, asked: &Asked, depth: usize) -> Result<(Head, String)> {
  let answer = ask(frame, None, &CONTENT, &asked.call()?, false).await?;
  complete(frame, &answer, asked, depth).await
}

/// The answer of a document, with what is in the documents of other origins put where
/// their iframes are.
async fn complete(frame: &Frame, answer: &str, asked: &Asked, depth: usize) -> Result<(Head, String)> {
  let (head, capture) = answer.split_once('\n').unwrap_or((answer, ""));
  let head = serde_json::from_str(head)?;
  let foreign = asked
    .capture
    .as_ref()
    .is_some_and(|capture| capture.frames == Frames::All);
  if !foreign || depth >= MAX_FRAME_DEPTH || !capture.contains("\n@f") {
    return Ok((head, capture.to_owned()));
  }
  let inner = Asked {
    capture: asked.capture.clone(),
    ..Asked::default()
  };
  // The capture up to where each such document goes, and which it is.
  let mut parts: Vec<(&str, usize)> = Vec::new();
  let mut rest = capture;
  let mut at = 0;
  for line in capture.split_inclusive('\n') {
    at += line.len();
    let index = line.strip_prefix("@f").and_then(|index| index.trim_end().parse().ok());
    if let (Some(index), Some((before, after))) = (index, rest.split_at_checked(at)) {
      parts.push((before, index));
      (rest, at) = (after, 0);
    }
  }
  let documents = parts
    .iter()
    .map(|&(_, index)| foreign_document(frame, index, &inner, depth));
  let documents = futures::future::join_all(documents).await;
  let mut whole = String::with_capacity(capture.len() + documents.iter().map(String::len).sum::<usize>());
  for ((before, _), document) in parts.iter().zip(documents) {
    whole.push_str(before);
    if !document.is_empty() {
      whole.push_str(&document);
      whole.push('\n');
    }
  }
  whole.push_str(rest);
  Ok((head, whole))
}

/// What is in an iframe of another origin, or nothing when it is gone or never loaded:
/// the page around it is still worth reading.
async fn foreign_document(frame: &Frame, index: usize, asked: &Asked, depth: usize) -> String {
  let read = async {
    let owner = frame
      .evaluate_handle(format!("() => window.__fdContent.frames[{index}]"))
      .await?;
    let document = match owner.as_element() {
      Some(element) => element.content_frame().await?,
      None => None,
    };
    let _ = owner.dispose().await;
    match document {
      Some(document) => Box::pin(read(&document, asked, depth + 1))
        .await
        .map(|(_, capture)| capture),
      None => Ok(String::new()),
    }
  };
  let text: Result<String> = read.await;
  text.unwrap_or_else(|error| {
    tracing::debug!(%error, "an iframe was not read");
    String::new()
  })
}

impl Asked {
  fn call(&self) -> Result<String> {
    Ok(format!("read(root, {})", serde_json::to_string(self)?))
  }

  fn markdown(options: &MarkdownOptions) -> Self {
    Self {
      capture: Some(options.capture()),
      ..Self::default()
    }
  }
}

async fn markdown_of(frame: &Frame, options: &MarkdownOptions) -> Result<String> {
  let (_, capture) = read(frame, &Asked::markdown(options), 0).await?;
  Ok(PageText::new(capture, frame.url()).markdown(options.rendering()).0)
}

fn extraction_call(spec: &ExtractSpec) -> Result<String> {
  Ok(format!("extract(root, {})", serde_json::to_string(&spec.asked())?))
}

async fn extract_from(frame: &Frame, spec: &ExtractSpec) -> Result<serde_json::Value> {
  frame.page().inner().ensure_engine_injected().await?;
  let answer = ask(frame, None, &CONTENT, &extraction_call(spec)?, false).await?;
  let raw = serde_json::from_str(&answer)?;
  if !spec.reads_what_the_page_says() {
    return spec.finish(raw, None);
  }
  let asked = Asked {
    metadata: true,
    ..Asked::markdown(&MarkdownOptions::default())
  };
  let (head, capture) = read(frame, &asked, 0).await?;
  let tables = PageText::new(capture, frame.url()).tables(false, DEFAULT_MAX_TABLES, DEFAULT_MAX_TABLE_ROWS);
  let (_, metadata) = head.metadata.unwrap_or_default().into_metadata();
  spec.finish(raw, Some((&metadata, &tables)))
}

// ─── The methods ────────────────────────────────────────────────────────────

impl Frame {
  /// The frame's document as Markdown: what a person can see of it, shadow trees and
  /// iframes included, with links in full.
  ///
  /// # Errors
  ///
  /// Returns an error if the document goes away meanwhile.
  #[track_caller]
  pub fn markdown(&self) -> Action<'static, MarkdownOptions, String> {
    let frame = self.clone();
    Action::new(move |options: MarkdownOptions| {
      Box::pin(async move {
        let params = serde_json::to_value(&options)?;
        let page = frame.page().clone();
        page
          .traced_as("Frame", "markdown", params, markdown_of(&frame, &options))
          .await
      })
    })
  }

  /// Typed data from the frame's document. See [`Page::extract`], which can also follow
  /// the pages of a list.
  ///
  /// # Errors
  ///
  /// As [`Page::extract`].
  #[track_caller]
  pub fn extract(&self, spec: impl Into<ExtractSpec>) -> Action<'static, ExtractOptions, serde_json::Value> {
    let frame = self.clone();
    let spec = spec.into();
    Action::new(move |options: ExtractOptions| {
      Box::pin(async move {
        spec.check()?;
        one_page_only(&options)?;
        extract_from(&frame, &spec).await
      })
    })
  }
}

impl Locator {
  /// The element as Markdown. See [`Frame::markdown`].
  ///
  /// # Errors
  ///
  /// Returns an error if no element matches in time.
  #[track_caller]
  pub fn markdown(&self) -> Action<'static, MarkdownOptions, String> {
    let locator = self.clone();
    Action::new(move |options: MarkdownOptions| {
      Box::pin(async move {
        let asked = Asked::markdown(&options);
        let (frame, answer) = locator.ask_content("markdown", options.timeout, &asked.call()?).await?;
        let (_, capture) = complete(&frame, &answer, &asked, 0).await?;
        Ok(PageText::new(capture, frame.url()).markdown(options.rendering()).0)
      })
    })
  }

  /// Typed data from the element, which selectors start from. See [`Page::extract`].
  ///
  /// # Errors
  ///
  /// As [`Page::extract`], and if no element matches in time.
  #[track_caller]
  pub fn extract(&self, spec: impl Into<ExtractSpec>) -> Action<'static, ExtractOptions, serde_json::Value> {
    let locator = self.clone();
    let spec = spec.into();
    Action::new(move |options: ExtractOptions| {
      Box::pin(async move {
        spec.check()?;
        one_page_only(&options)?;
        let (_, answer) = locator
          .ask_content("extract", options.timeout, &extraction_call(&spec)?)
          .await?;
        spec.finish(serde_json::from_str(&answer)?, None)
      })
    })
  }
}

fn one_page_only(options: &ExtractOptions) -> Result<()> {
  if options.next.is_some() || options.pages.is_some() {
    return Err(FerriError::invalid_argument(
      "next",
      "only page.extract() goes on to the next page",
    ));
  }
  Ok(())
}

impl Page {
  /// The page as Markdown. See [`Frame::markdown`].
  ///
  /// # Errors
  ///
  /// Returns an error if the document goes away meanwhile.
  #[track_caller]
  pub fn markdown(&self) -> Action<'static, MarkdownOptions, String> {
    let frame = self.main_frame();
    Action::new(move |options: MarkdownOptions| {
      Box::pin(async move {
        let params = serde_json::to_value(&options)?;
        let page = frame.page().clone();
        page.traced("markdown", params, markdown_of(&frame, &options)).await
      })
    })
  }

  /// Typed data from the page, by a spec that names a selector for each field or by a
  /// JSON Schema.
  ///
  /// ```no_run
  /// # async fn example(page: ferridriver::Page) -> ferridriver::error::Result<()> {
  /// let data = page
  ///   .extract(serde_json::json!({
  ///     "title": "h1",
  ///     "products": [{
  ///       "selector": ".card",
  ///       "fields": { "name": "h3", "url": "a@href", "price": { "selector": ".price", "type": "number" } }
  ///     }]
  ///   }))
  ///   .next("a[rel=next]")
  ///   .pages(5)
  ///   .await?;
  /// # Ok(())
  /// # }
  /// ```
  ///
  /// # Errors
  ///
  /// Returns an error if the spec or a selector in it does not read, if a field that is
  /// required is missing, or if the data does not satisfy the schema.
  #[track_caller]
  pub fn extract(&self, spec: impl Into<ExtractSpec>) -> Action<'static, ExtractOptions, serde_json::Value> {
    let page = self.clone();
    let spec = spec.into();
    Action::new(move |options: ExtractOptions| {
      Box::pin(async move {
        spec.check()?;
        page
          .traced("extract", serde_json::json!({}), page.extract_pages(&spec, &options))
          .await
      })
    })
  }

  async fn extract_pages(&self, spec: &ExtractSpec, options: &ExtractOptions) -> Result<serde_json::Value> {
    let mut data = extract_from(&self.main_frame(), spec).await?;
    let Some(next) = &options.next else {
      return Ok(data);
    };
    let mut seen = vec![self.url()];
    for _ in 1..options.pages.unwrap_or(DEFAULT_PAGES) {
      if !self.go_to_next(next, &mut seen, options.timeout).await? {
        break;
      }
      let more = extract_from(&self.main_frame(), spec).await?;
      if !append(&mut data, more) {
        break;
      }
    }
    Ok(data)
  }

  /// Follow the link or press the button that leads on. Answers whether there was one.
  async fn go_to_next(&self, next: &str, seen: &mut Vec<String>, timeout: Option<u64>) -> Result<bool> {
    let link = self.locator(next).first();
    if link.count().await? == 0 || !link.is_visible().await? || !link.is_enabled().await? {
      return Ok(false);
    }
    let url: Option<String> = link
      .evaluate("e => e.closest('a[href]') && !(e.getAttribute('href') || '').startsWith('#') ? e.closest('a[href]').href : null")
      .await?;
    if let Some(url) = url.filter(|url| url.starts_with("http") || url.starts_with("file:")) {
      if seen.contains(&url) {
        return Ok(false);
      }
      let options = crate::options::GotoOptions {
        timeout,
        ..Default::default()
      };
      self.goto(&url).options(options).await?;
      seen.push(url);
      return Ok(true);
    }
    let before: String = self.evaluate("() => document.body.innerText").await?;
    link.click().await?;
    let changed = self
      .wait_for_function("before => document.body.innerText !== before")
      .arg(&before)
      .timeout(timeout.unwrap_or_else(|| self.default_timeout()))
      .await;
    match changed {
      Ok(_) => Ok(true),
      // A button that changes nothing any more is the end of the list.
      Err(error) if error.is_timeout_error() => Ok(false),
      Err(error) => Err(error),
    }
  }

  /// What the page says and says about itself, everything asked for from one visit.
  ///
  /// # Errors
  ///
  /// Returns an error if `selector` matches no element in time, or if the document goes
  /// away meanwhile.
  #[track_caller]
  pub fn extract_structured(&self) -> Action<'static, StructuredOptions, StructuredExtraction> {
    let page = self.clone();
    Action::new(move |options: StructuredOptions| {
      Box::pin(async move {
        let params = serde_json::to_value(&options)?;
        page
          .traced("extractStructured", params, page.extract_structured_impl(&options))
          .await
      })
    })
  }

  async fn extract_structured_impl(&self, options: &StructuredOptions) -> Result<StructuredExtraction> {
    let asked = Asked {
      capture: options.reads_text().then(|| options.reading().capture()),
      metadata: true,
      forms: options.has(Section::Forms),
    };
    let reading = async {
      match options.selector() {
        Some(selector) => {
          let element = self.locator(selector).first();
          let call = asked.call()?;
          let (frame, answer) = element.ask_content("extractStructured", options.timeout, &call).await?;
          complete(&frame, &answer, &asked, 0).await
        },
        None => read(&self.main_frame(), &asked, 0).await,
      }
    };
    let (read, aria) = tokio::join!(reading, self.aria_of(options));
    let ((head, capture), aria) = (read?, aria?);
    let mut extraction = options.answer(self.url(), head, &PageText::new(capture, self.url()));
    extraction.aria_summary = aria;
    if let Some(schema) = &options.schema {
      extraction.check(schema)?;
    }
    Ok(extraction)
  }

  async fn aria_of(&self, options: &StructuredOptions) -> Result<Option<String>> {
    if !options.has(Section::Aria) {
      return Ok(None);
    }
    let view = crate::snapshot::SnapshotOptions {
      selector: options.selector().map(|selector| format!("{selector} >> nth=0")),
      timeout: options.timeout,
      max_chars: options.max_chars,
      ..Default::default()
    };
    Ok(Some(self.view(&view).await?.full))
  }
}

impl StructuredOptions {
  fn has(&self, section: Section) -> bool {
    const USUAL: &[Section] = &[Section::Metadata, Section::Tables, Section::Markdown];
    self.include.as_deref().unwrap_or(USUAL).contains(&section)
  }

  fn selector(&self) -> Option<&str> {
    let selector = self.selector.as_deref()?.trim();
    (!selector.is_empty()).then_some(selector)
  }

  /// Whether links, images or tables are asked for, which a budget for text does not cut.
  fn collects(&self) -> bool {
    [Section::Links, Section::Images, Section::Tables]
      .into_iter()
      .any(|section| self.has(section))
  }

  fn reads_text(&self) -> bool {
    self.collects() || self.has(Section::Markdown) || self.has(Section::Text)
  }

  fn reading(&self) -> MarkdownOptions {
    MarkdownOptions {
      main: self.main,
      links: self.links,
      images: self.images,
      frames: self.frames,
      collapsed: self.collapsed,
      max_chars: self.max_chars.filter(|_| !self.collects()),
      timeout: None,
    }
  }

  /// The sections asked for, out of what was read.
  fn answer(&self, url: String, head: Head, text: &PageText) -> StructuredExtraction {
    let (title, metadata) = head.metadata.unwrap_or_default().into_metadata();
    let main = self.main.unwrap_or(false);
    let render = RenderOptions {
      max_chars: self.max_chars,
      ..self.reading().rendering()
    };
    let (markdown, markdown_cut) = self.has(Section::Markdown).then(|| text.markdown(render)).unzip();
    let (plain, plain_cut) = self.has(Section::Text).then(|| text.text(render)).unzip();
    StructuredExtraction {
      url,
      title,
      metadata: if self.has(Section::Metadata) {
        metadata
      } else {
        Metadata::default()
      },
      tables: self.has(Section::Tables).then(|| {
        text.tables(
          main,
          self.max_tables.unwrap_or(DEFAULT_MAX_TABLES),
          self.max_table_rows.unwrap_or(DEFAULT_MAX_TABLE_ROWS),
        )
      }),
      links: self.has(Section::Links).then(|| text.links(main)),
      images: self.has(Section::Images).then(|| text.images(main)),
      forms: head.forms,
      markdown,
      text: plain,
      truncated: markdown_cut == Some(true) || plain_cut == Some(true),
      ..StructuredExtraction::default()
    }
  }
}

impl StructuredExtraction {
  /// Check all of this against `schema` and note the outcome.
  ///
  /// # Errors
  ///
  /// Returns an error if it cannot be written as JSON.
  pub fn check(&mut self, schema: &serde_json::Value) -> Result<()> {
    (self.schema_valid, self.schema_errors) = (None, Vec::new());
    let errors = super::spec::validate_json_schema(&serde_json::to_value(&*self)?, schema);
    self.schema_valid = Some(errors.is_empty());
    self.schema_errors = errors;
    Ok(())
  }
}

/// Add the lists of `more` to those of `data`. Answers whether they had anything.
fn append(data: &mut serde_json::Value, more: serde_json::Value) -> bool {
  match (data, more) {
    (serde_json::Value::Array(data), serde_json::Value::Array(more)) => {
      let grew = !more.is_empty();
      data.extend(more);
      grew
    },
    (serde_json::Value::Object(data), serde_json::Value::Object(more)) => {
      let mut grew = false;
      for (name, more) in more {
        if let Some(data) = data.get_mut(&name) {
          grew |= append(data, more);
        }
      }
      grew
    },
    _ => false,
  }
}

/// Names and values by name, in order.
pub(super) type Named = BTreeMap<String, String>;

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn the_lists_of_the_next_page_go_on_and_the_rest_stays() {
    let mut data = json!({ "title": "One", "items": [1, 2], "side": { "tags": ["a"] } });
    assert!(append(
      &mut data,
      json!({ "title": "Two", "items": [3], "side": { "tags": [] } })
    ));
    assert_eq!(
      data,
      json!({ "title": "One", "items": [1, 2, 3], "side": { "tags": ["a"] } })
    );
    assert!(!append(&mut data, json!({ "title": "Three", "items": [] })));
  }

  #[test]
  fn a_schema_is_checked_against_all_of_the_answer() -> Result<()> {
    let mut extraction = StructuredExtraction {
      url: "https://example.com/product".into(),
      title: "Acme Widget".into(),
      tables: Some(vec![ExtractedTable::default()]),
      ..StructuredExtraction::default()
    };
    extraction.check(&json!({
      "type": "object",
      "required": ["url", "title", "tables"],
      "properties": { "title": { "type": "string", "minLength": 1 }, "tables": { "type": "array", "minItems": 1 } }
    }))?;
    assert_eq!(
      (extraction.schema_valid, extraction.schema_errors.len()),
      (Some(true), 0)
    );

    extraction.check(&json!({ "required": ["canonicalUrl"], "properties": { "title": { "type": "integer" } } }))?;
    assert_eq!(extraction.schema_valid, Some(false));
    assert!(
      extraction
        .schema_errors
        .iter()
        .any(|error| error.contains("missing required property 'canonicalUrl'"))
    );
    assert!(extraction.schema_errors.iter().any(|error| error.contains("$.title")));
    Ok(())
  }
}
