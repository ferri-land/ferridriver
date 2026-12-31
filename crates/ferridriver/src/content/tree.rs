//! What `injected/pageContent.ts` read off a page, as a tree that borrows from it.

use std::ops::Range;

/// Declares [`Tag`] with the name each has in a capture.
macro_rules! tags {
  ($($variant:ident = $name:literal),+ $(,)?) => {
    /// The elements the converter tells apart.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Tag { $($variant),+ }

    impl Tag {
      fn named(name: &str) -> Self {
        match name { $($name => Self::$variant,)+ _ => Self::Div }
      }
    }
  };
}

tags! {
  Div = "div", H1 = "h1", H2 = "h2", H3 = "h3", H4 = "h4", H5 = "h5", H6 = "h6", P = "p", Ul = "ul", Ol = "ol",
  Menu = "menu", Li = "li", Dl = "dl", Dt = "dt", Dd = "dd", Blockquote = "blockquote", Pre = "pre", Table = "table",
  Caption = "caption", Thead = "thead", Tbody = "tbody", Tfoot = "tfoot", Tr = "tr", Td = "td", Th = "th", Hr = "hr",
  Br = "br", Img = "img", A = "a", Strong = "strong", B = "b", Em = "em", I = "i", Del = "del", S = "s",
  Strike = "strike", Code = "code", Kbd = "kbd", Samp = "samp", Sup = "sup", Sub = "sub", Q = "q",
  Details = "details", Summary = "summary", Figure = "figure", Figcaption = "figcaption", Main = "main",
  Article = "article", Section = "section", Nav = "nav", Aside = "aside", Header = "header", Footer = "footer",
  Form = "form", Address = "address", Iframe = "iframe", Button = "button", Rt = "rt", Video = "video",
  Audio = "audio", Label = "label", Textarea = "textarea", Select = "select", Input = "input", Math = "math", Source = "source",
}

impl Tag {
  pub(crate) fn heading_level(self) -> Option<usize> {
    Some(match self {
      Self::H1 => 1,
      Self::H2 => 2,
      Self::H3 => 3,
      Self::H4 => 4,
      Self::H5 => 5,
      Self::H6 => 6,
      _ => return None,
    })
  }

  /// Elements that say something without holding anything.
  pub(crate) fn is_replaced(self) -> bool {
    matches!(self, Self::Img | Self::Input | Self::Video | Self::Audio)
  }

  pub(crate) fn is_list(self) -> bool {
    matches!(self, Self::Ul | Self::Ol | Self::Menu)
  }
}

/// An attribute of a captured element, by the letter it travels under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Attr {
  Href = b'h',
  /// The name an element has for who cannot see it: `alt`, `aria-label`, `title`.
  Label = b'l',
  Number = b'n',
  Columns = b'x',
  Rows = b'y',
  Language = b'g',
  Checked = b'k',
  /// `class` and `id`.
  Hint = b'c',
  Consent = b'o',
  Role = b'r',
  Display = b'd',
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Kind<'a> {
  Text {
    text: &'a str,
    /// Whether white space shows, `\r` standing for a line feed.
    keeps_space: bool,
  },
  Element {
    tag: Tag,
    block: bool,
    /// Set apart from its neighbours in the line, as a box of its own is.
    apart: bool,
    attributes: u32,
    attribute_count: u8,
  },
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Node<'a> {
  pub kind: Kind<'a>,
  /// One past the last descendant.
  pub end: u32,
}

/// The nodes in document order, each before its descendants.
#[derive(Debug, Default)]
pub(crate) struct Tree<'a> {
  pub nodes: Vec<Node<'a>>,
  attributes: Vec<(u8, &'a str)>,
  /// The reading stopped before the page did.
  pub truncated: bool,
}

impl<'a> Tree<'a> {
  pub(crate) fn parse(capture: &'a str) -> Self {
    let mut tree = Self::default();
    let mut open: Vec<u32> = Vec::new();
    for line in capture.split('\n') {
      let Some(&mark) = line.as_bytes().first() else {
        continue;
      };
      let rest = line.get(1..).unwrap_or_default();
      let here = index(tree.nodes.len());
      match mark {
        b'"' | b'\'' => tree.nodes.push(Node {
          kind: Kind::Text {
            text: rest,
            keeps_space: mark == b'\'',
          },
          end: here + 1,
        }),
        b'+' => {
          let flags = rest.as_bytes().first().map_or(0, |flags| flags.wrapping_sub(b'0'));
          open.push(here);
          tree.nodes.push(Node {
            kind: Kind::Element {
              tag: Tag::named(rest.get(1..).unwrap_or_default()),
              block: flags & 1 != 0,
              apart: flags & 2 != 0,
              attributes: index(tree.attributes.len()),
              attribute_count: 0,
            },
            end: here + 1,
          });
        },
        b'@' => {
          if let (
            Some(Node {
              kind: Kind::Element { attribute_count, .. },
              ..
            }),
            Some(&key),
          ) = (tree.nodes.last_mut(), rest.as_bytes().first())
          {
            *attribute_count += 1;
            tree.attributes.push((key, rest.get(1..).unwrap_or_default()));
          }
        },
        b'-' => {
          if let Some(node) = open.pop().and_then(|at| tree.nodes.get_mut(at as usize)) {
            node.end = here;
          }
        },
        b'!' => tree.truncated = true,
        _ => {},
      }
    }
    // A capture that stopped at its limit still closes what it opened, but one cut in
    // the middle by a protocol would not.
    let end = index(tree.nodes.len());
    for at in open {
      if let Some(node) = tree.nodes.get_mut(at as usize) {
        node.end = end;
      }
    }
    tree
  }

  pub(crate) fn len(&self) -> usize {
    self.nodes.len()
  }

  pub(crate) fn end(&self, at: usize) -> usize {
    self.nodes[at].end as usize
  }

  pub(crate) fn tag(&self, at: usize) -> Option<Tag> {
    match self.nodes[at].kind {
      Kind::Element { tag, .. } => Some(tag),
      Kind::Text { .. } => None,
    }
  }

  pub(crate) fn is_block(&self, at: usize) -> bool {
    matches!(self.nodes[at].kind, Kind::Element { block: true, .. })
  }

  pub(crate) fn attribute(&self, at: usize, name: Attr) -> Option<&'a str> {
    let Kind::Element {
      attributes,
      attribute_count,
      ..
    } = self.nodes[at].kind
    else {
      return None;
    };
    let from = attributes as usize;
    self.attributes[from..from + usize::from(attribute_count)]
      .iter()
      .find(|(key, _)| *key == name as u8)
      .map(|(_, value)| *value)
  }

  pub(crate) fn number(&self, at: usize, name: Attr) -> Option<i64> {
    self.attribute(at, name)?.trim().parse().ok()
  }

  /// The children of the node at `at`.
  pub(crate) fn children(&self, at: usize) -> Siblings<'_, 'a> {
    self.siblings(at + 1..self.end(at))
  }

  /// The nodes at the top of `range`, which holds whole subtrees.
  pub(crate) fn siblings(&self, range: Range<usize>) -> Siblings<'_, 'a> {
    Siblings { tree: self, range }
  }

  pub(crate) fn descendants(&self, at: usize) -> Range<usize> {
    at + 1..self.end(at)
  }
}

pub(crate) struct Siblings<'t, 'a> {
  tree: &'t Tree<'a>,
  range: Range<usize>,
}

impl Iterator for Siblings<'_, '_> {
  type Item = usize;

  fn next(&mut self) -> Option<usize> {
    let at = self.range.start;
    if at >= self.range.end {
      return None;
    }
    self.range.start = self.tree.end(at);
    Some(at)
  }
}

/// A capture is a string, which no protocol carries at four billion lines.
fn index(at: usize) -> u32 {
  u32::try_from(at).unwrap_or(u32::MAX)
}
