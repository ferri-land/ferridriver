//! What a page says: Markdown, text, links, tables, metadata and typed data.
//!
//! One pass in the page (`injected/pageContent.ts`) reads what a person can see, and
//! everything here is made from that: every output of every surface, so none can show
//! what another leaves out. `docs/data-tools.md` has the reasons and the measurements.

mod collect;
mod inline;
mod main_content;
mod markdown;
mod metadata;
mod read;
mod spec;
mod table;
mod tree;

pub use collect::{ExtractedImage, ExtractedLink};
pub use markdown::LinkStyle;
pub use metadata::{LinkedDocument, Metadata};
pub(crate) use read::{CONTENT, PageScript, ask};
pub use read::{
  ExtractOptions, ExtractedForm, FormChoice, FormField, MarkdownOptions, Section, StructuredExtraction,
  StructuredOptions,
};
pub use spec::{ExtractSpec, validate_json_schema};
pub use table::ExtractedTable;

use markdown::Rendering;
use tree::Tree;

/// How a [`PageText`] is rendered.
#[derive(Debug, Clone, Copy, Default)]
pub struct RenderOptions {
  /// Only what the page is about, without the site around it.
  pub main: bool,
  /// How links are written.
  pub links: LinkStyle,
  /// Leave out images.
  pub without_images: bool,
  /// Characters after which the output ends, at the end of a block.
  pub max_chars: Option<usize>,
}

/// What was read off a page in one visit, to be rendered as often as asked.
#[derive(Debug, Clone, Default)]
pub struct PageText {
  capture: String,
  url: String,
}

impl PageText {
  pub(crate) fn new(capture: String, url: String) -> Self {
    Self { capture, url }
  }

  /// The page as Markdown, and whether it was cut.
  #[must_use]
  pub fn markdown(&self, options: RenderOptions) -> (String, bool) {
    self.render(options, false)
  }

  /// The page as text without markup, and whether it was cut.
  #[must_use]
  pub fn text(&self, options: RenderOptions) -> (String, bool) {
    self.render(options, true)
  }

  /// The text inside of the one element that was read: what an item says, without the
  /// mark of its list.
  pub(crate) fn text_inside(&self) -> String {
    let tree = Tree::parse(&self.capture);
    // An element that means nothing of its own is not in the tree, only what it holds.
    let inside = match tree.siblings(0..tree.len()).collect::<Vec<_>>()[..] {
      [only] if tree.tag(only).is_some_and(|tag| !tag.is_replaced()) => tree.descendants(only),
      _ => 0..tree.len(),
    };
    let rendering = Rendering {
      plain: true,
      ..Rendering::default()
    };
    markdown::render(&tree, inside, rendering).0
  }

  fn render(&self, options: RenderOptions, plain: bool) -> (String, bool) {
    let tree = Tree::parse(&self.capture);
    let skip = options.main.then(|| main_content::select(&tree));
    markdown::render(
      &tree,
      0..tree.len(),
      Rendering {
        plain,
        links: options.links,
        without_images: options.without_images,
        max_chars: options.max_chars,
        skip: skip.as_deref(),
        url: &self.url,
      },
    )
  }

  /// The links, each with the text it shows, once for each URL and text.
  #[must_use]
  pub fn links(&self, main: bool) -> Vec<ExtractedLink> {
    let tree = Tree::parse(&self.capture);
    let skip = main.then(|| main_content::select(&tree));
    collect::links(&tree, skip.as_deref(), &self.url)
  }

  /// The images a page shows, each once.
  #[must_use]
  pub fn images(&self, main: bool) -> Vec<ExtractedImage> {
    let tree = Tree::parse(&self.capture);
    let skip = main.then(|| main_content::select(&tree));
    collect::images(&tree, skip.as_deref())
  }

  /// The tables that hold data, not those that arrange the page.
  #[must_use]
  pub fn tables(&self, main: bool, max_tables: usize, max_rows: usize) -> Vec<ExtractedTable> {
    let tree = Tree::parse(&self.capture);
    let skip = main.then(|| main_content::select(&tree));
    collect::tables(&tree, skip.as_deref(), max_tables, max_rows)
  }
}

#[cfg(test)]
mod tests;
