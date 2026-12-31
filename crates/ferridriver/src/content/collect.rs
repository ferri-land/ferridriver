//! Links, images and tables, as data.

use rustc_hash::FxHashSet;
use serde::{Deserialize, Serialize};

use super::inline::{Inline, Place, Style};
use super::table::{ExtractedTable, Grid};
use super::tree::{Attr, Kind, Tag, Tree};

/// A link a person can see on the page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedLink {
  /// Where it goes, in full.
  pub url: String,
  /// What it says: its text, or the name of its image.
  pub text: String,
  /// Whether it stays on the page's own origin.
  pub internal: bool,
  /// The part of the page it is in: `nav`, `header`, `footer`, `aside` or `main`.
  pub region: String,
}

/// An image a person can see on the page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedImage {
  /// Where it comes from, in full.
  pub url: String,
  /// Its `alt` text.
  pub alt: String,
}

fn walk(tree: &Tree<'_>, skip: Option<&[bool]>, mut visit: impl FnMut(usize, Tag)) {
  let mut at = 0;
  while at < tree.len() {
    if skip.is_some_and(|skip| skip.get(at) == Some(&true)) {
      at = tree.end(at);
      continue;
    }
    if let Some(tag) = tree.tag(at) {
      visit(at, tag);
    }
    at += 1;
  }
}

pub(super) fn links(tree: &Tree<'_>, skip: Option<&[bool]>, page: &str) -> Vec<ExtractedLink> {
  let origin = origin(page);
  let mut seen = FxHashSet::default();
  let mut links = Vec::new();
  let mut regions: Vec<(usize, &str)> = Vec::new();
  walk(tree, skip, |at, tag| {
    while regions.last().is_some_and(|&(end, _)| end <= at) {
      regions.pop();
    }
    let region = match tag {
      Tag::Nav => "nav",
      Tag::Header => "header",
      Tag::Footer => "footer",
      Tag::Aside => "aside",
      Tag::Main | Tag::Article => "main",
      _ => "",
    };
    if !region.is_empty() {
      regions.push((tree.end(at), region));
    }
    if tag != Tag::A {
      return;
    }
    let Some(url) = tree.attribute(at, Attr::Href) else {
      return;
    };
    let text = Some(plain_text(tree, at)).filter(|text| !text.is_empty());
    let text = text.unwrap_or_else(|| tree.attribute(at, Attr::Label).unwrap_or_default().to_owned());
    if seen.insert((url, text.clone())) {
      links.push(ExtractedLink {
        url: url.to_owned(),
        text,
        internal: origin.is_some() && self::origin(url) == origin,
        region: regions.last().map_or("main", |(_, region)| region).to_owned(),
      });
    }
  });
  links
}

fn origin(url: &str) -> Option<&str> {
  let (scheme, rest) = url.split_once("://")?;
  let host = rest.split(['/', '?', '#']).next()?;
  url.get(..scheme.len() + "://".len() + host.len())
}

pub(super) fn images(tree: &Tree<'_>, skip: Option<&[bool]>) -> Vec<ExtractedImage> {
  let mut seen = FxHashSet::default();
  let mut images = Vec::new();
  walk(tree, skip, |at, tag| {
    if tag == Tag::Img
      && let Some(url) = tree.attribute(at, Attr::Href)
      && seen.insert(url)
    {
      images.push(ExtractedImage {
        url: url.to_owned(),
        alt: tree.attribute(at, Attr::Label).unwrap_or_default().to_owned(),
      });
    }
  });
  images
}

pub(super) fn tables(
  tree: &Tree<'_>,
  skip: Option<&[bool]>,
  max_tables: usize,
  max_rows: usize,
) -> Vec<ExtractedTable> {
  let mut tables = Vec::new();
  walk(tree, skip, |at, tag| {
    if tag != Tag::Table || tables.len() >= max_tables {
      return;
    }
    let Some(grid) = Grid::of(tree, at, skip) else {
      return;
    };
    let mut rows = grid.rows.iter().map(|row| {
      row
        .iter()
        .map(|cell| cell.map_or_else(String::new, |cell| plain_text(tree, cell)))
        .collect()
    });
    tables.push(ExtractedTable {
      caption: grid
        .caption
        .map(|caption| plain_text(tree, caption))
        .filter(|text| !text.is_empty()),
      headers: if grid.header_rows > 0 {
        rows.next().unwrap_or_default()
      } else {
        Vec::new()
      },
      truncated: rows.len() > max_rows,
      rows: rows.take(max_rows).collect(),
    });
  });
  tables
}

/// The text of a node on one line, images by their names.
pub(super) fn plain_text(tree: &Tree<'_>, at: usize) -> String {
  let mut inline = Inline::styled(Style {
    plain: true,
    place: Place::Line,
    ..Style::default()
  });
  for at in tree.descendants(at) {
    match tree.nodes[at].kind {
      Kind::Text { text, .. } => inline.text(text),
      Kind::Element { tag: Tag::Img, .. } => {
        inline.space();
        inline.text(tree.attribute(at, Attr::Label).unwrap_or_default());
        inline.space();
      },
      Kind::Element { tag, block, apart, .. } => {
        if block || apart || tag == Tag::Br {
          inline.space();
        }
      },
    }
  }
  inline.finish().unwrap_or_default()
}
