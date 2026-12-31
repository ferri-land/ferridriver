//! Options of the methods that read what a page says.

use ferridriver::content::{LinkStyle, Section};
use napi::Result;
use napi_derive::napi;

use super::f64_to_u64;

fn size(value: Option<f64>) -> Option<usize> {
  value.map(|value| usize::try_from(f64_to_u64(value)).unwrap_or(usize::MAX))
}

fn refused(option: &str, error: &serde_json::Error) -> napi::Error {
  napi::Error::new(napi::Status::InvalidArg, format!("{option}: {error}"))
}

fn links(links: Option<String>) -> Result<Option<LinkStyle>> {
  links
    .map(|name| serde_json::from_value(name.into()).map_err(|error| refused("links", &error)))
    .transpose()
}

/// Options of `page.markdown()`, `frame.markdown()` and `locator.markdown()`.
#[napi(object, object_to_js = false)]
#[derive(Debug, Clone, Default)]
pub struct MarkdownOptions {
  /// Only what the page is about, without menus, footers, banners and comments.
  pub main: Option<bool>,
  /// How links are written: `'inline'` unless told otherwise.
  #[napi(ts_type = "'inline' | 'reference' | 'none'")]
  pub links: Option<String>,
  /// Whether images are written. They are.
  pub images: Option<bool>,
  /// Whether the documents of iframes are read too. They are, but with `main` only
  /// those of the page's own origin.
  pub frames: Option<bool>,
  /// Whether the bodies of closed `<details>` are read. They are not.
  pub collapsed: Option<bool>,
  /// Characters after which the output ends, at the end of a block.
  pub max_chars: Option<f64>,
  /// For a locator, how long to wait for its element, in milliseconds.
  pub timeout: Option<f64>,
  #[napi(ts_type = "AbortSignal")]
  pub signal: Option<crate::abort::Signal>,
}

impl TryFrom<MarkdownOptions> for ferridriver::content::MarkdownOptions {
  type Error = napi::Error;

  fn try_from(options: MarkdownOptions) -> Result<Self> {
    Ok(Self {
      main: options.main,
      links: links(options.links)?,
      images: options.images,
      frames: options.frames,
      collapsed: options.collapsed,
      max_chars: size(options.max_chars),
      timeout: options.timeout.map(f64_to_u64),
    })
  }
}

/// Options of `page.extractStructured()`.
#[napi(object, object_to_js = false)]
#[derive(Debug, Clone, Default)]
pub struct StructuredOptions {
  /// What to answer with: metadata, tables and Markdown unless told otherwise.
  #[napi(ts_type = "('markdown' | 'text' | 'links' | 'images' | 'tables' | 'metadata' | 'forms' | 'aria')[]")]
  pub include: Option<Vec<String>>,
  /// Only this element, by any selector a locator takes.
  pub selector: Option<String>,
  /// Only what the page is about.
  pub main: Option<bool>,
  /// How links are written in Markdown.
  #[napi(ts_type = "'inline' | 'reference' | 'none'")]
  pub links: Option<String>,
  /// Whether images are written in Markdown.
  pub images: Option<bool>,
  /// Whether the documents of iframes are read too.
  pub frames: Option<bool>,
  /// Whether the bodies of closed `<details>` are read.
  pub collapsed: Option<bool>,
  /// Characters of Markdown, of text and of the accessibility tree, each.
  pub max_chars: Option<f64>,
  /// How many tables at most.
  pub max_tables: Option<f64>,
  /// How many rows of each table at most.
  pub max_table_rows: Option<f64>,
  /// A JSON Schema that the answer is checked against.
  #[napi(ts_type = "Record<string, unknown>")]
  pub schema: Option<serde_json::Value>,
  /// How long to wait for `selector`, in milliseconds.
  pub timeout: Option<f64>,
  #[napi(ts_type = "AbortSignal")]
  pub signal: Option<crate::abort::Signal>,
}

impl TryFrom<StructuredOptions> for ferridriver::content::StructuredOptions {
  type Error = napi::Error;

  fn try_from(options: StructuredOptions) -> Result<Self> {
    let include: Option<Vec<Section>> = options
      .include
      .map(|names| serde_json::from_value(names.into()).map_err(|error| refused("include", &error)))
      .transpose()?;
    Ok(Self {
      include,
      selector: options.selector,
      main: options.main,
      links: links(options.links)?,
      images: options.images,
      frames: options.frames,
      collapsed: options.collapsed,
      max_chars: size(options.max_chars),
      max_tables: size(options.max_tables),
      max_table_rows: size(options.max_table_rows),
      schema: options.schema,
      timeout: options.timeout.map(f64_to_u64),
    })
  }
}

/// Options of `extract()`. Only a page takes `next` and `pages`.
#[napi(object, object_to_js = false)]
#[derive(Debug, Clone, Default)]
pub struct ExtractOptions {
  /// The link or button that leads to the next page. Lists go on over the pages.
  pub next: Option<String>,
  /// How many pages at most: 10 unless told otherwise.
  pub pages: Option<f64>,
  /// How long to wait for a locator's element or for a next page, in milliseconds.
  pub timeout: Option<f64>,
  #[napi(ts_type = "AbortSignal")]
  pub signal: Option<crate::abort::Signal>,
}

impl From<ExtractOptions> for ferridriver::content::ExtractOptions {
  fn from(options: ExtractOptions) -> Self {
    Self {
      next: options.next,
      pages: size(options.pages),
      timeout: options.timeout.map(f64_to_u64),
    }
  }
}

crate::abort::signalled!(ExtractOptions, MarkdownOptions, StructuredOptions);
