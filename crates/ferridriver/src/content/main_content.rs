//! Which part of a page is what it is about, and which is the site around it.
//!
//! Text outside links is what tells them apart: menus, teasers and footers are made of
//! links. What the markup or a class name calls navigation goes first. Then the main
//! content is the smallest element that still holds nearly all the text that is left,
//! together with the page's title when that stands outside of it.

use super::tree::{Attr, Kind, Tag, Tree};

/// How much of the text the chosen element has to hold, out of [`WHOLE`].
const NEARLY_ALL: usize = 82;
/// An element with more of the text than this is never dropped for its name.
const TOO_MUCH_TO_DROP: usize = 40;
const WHOLE: usize = 100;
/// Less text than this makes no article, so only the site around it is dropped.
const ENOUGH: usize = 140;

/// Words in class names and ids of what surrounds an article.
const SURROUNDINGS: &[&str] = &[
  "ad",
  "ads",
  "advert",
  "advertisement",
  "adslot",
  "banner",
  "breadcrumb",
  "breadcrumbs",
  "catlinks",
  "comments",
  "cookie",
  "cookies",
  "consent",
  "disqus",
  "editsection",
  "footer",
  "masthead",
  "menu",
  "modal",
  "navbar",
  "navbox",
  "navigation",
  "newsletter",
  "noprint",
  "outbrain",
  "pager",
  "pagination",
  "paywall",
  "popup",
  "promo",
  "promoted",
  "promotion",
  "recirc",
  "recommended",
  "recommendations",
  "related",
  "share",
  "sharing",
  "sharethis",
  "shares",
  "sidebar",
  "signup",
  "skip",
  "social",
  "sponsor",
  "sponsored",
  "subscribe",
  "subscription",
  "taboola",
  "toolbar",
  "topnav",
];

#[derive(Debug, Clone, Copy, Default)]
struct Weight {
  text: usize,
  linked: usize,
}

impl Weight {
  fn plain(self) -> usize {
    self.text - self.linked
  }
}

/// The nodes to leave out so that the main content is left, by index.
pub(crate) fn select(tree: &Tree<'_>) -> Vec<bool> {
  let parents = parents(tree);
  let weights = weigh(tree, &parents, &vec![false; tree.len()]);
  let mut dropped = vec![false; tree.len()];
  let whole = weights.first().copied().unwrap_or_default().plain();

  let titles: Vec<usize> = (0..tree.len())
    .filter(|&at| tree.tag(at) == Some(Tag::H1) && !tree.attribute(at, Attr::Hint).is_some_and(names_surroundings))
    .collect();
  let mut at = 0;
  while at < tree.len() {
    if surrounds(tree, &parents, at, weights[at], whole, &titles) {
      drop_subtree(tree, &mut dropped, at);
      at = tree.end(at);
    } else {
      at += 1;
    }
  }

  let left = weigh(tree, &parents, &dropped);
  let Some(chosen) = choose(tree, &left, &dropped) else {
    return dropped;
  };
  let mut skip = vec![true; tree.len()];
  let mut keep = |at: usize| {
    let inside = at..tree.end(at);
    skip[inside.clone()].copy_from_slice(&dropped[inside]);
    let mut above = parents[at];
    while let Some(parent) = above {
      skip[parent] = false;
      above = parents[parent];
    }
  };
  keep(chosen);
  let holds_title = titles
    .iter()
    .any(|&title| title >= chosen && title < tree.end(chosen) && !dropped[title]);
  if !holds_title && let Some(&title) = titles.iter().rfind(|&&title| title < chosen && !dropped[title]) {
    keep(title);
    // What stands between the two is a date, a summary, a declaration.
    let mut at = tree.end(title);
    while at < chosen {
      let end = tree.end(at);
      if dropped[at] || end > chosen {
        at += if dropped[at] { end - at } else { 1 };
        continue;
      }
      if left[at].text > 0 && left[at].linked * 3 < left[at].text {
        keep(at);
      }
      at = end;
    }
  }
  skip
}

fn drop_subtree(tree: &Tree<'_>, dropped: &mut [bool], at: usize) {
  dropped[at..tree.end(at)].fill(true);
}

fn parents(tree: &Tree<'_>) -> Vec<Option<usize>> {
  let mut parents = vec![None; tree.len()];
  let mut open: Vec<usize> = Vec::new();
  for (at, parent) in parents.iter_mut().enumerate() {
    while open.last().is_some_and(|&last| tree.end(last) <= at) {
      open.pop();
    }
    *parent = open.last().copied();
    if matches!(tree.nodes[at].kind, Kind::Element { .. }) {
      open.push(at);
    }
  }
  parents
}

/// The text each node holds, and how much of it is in links.
fn weigh(tree: &Tree<'_>, parents: &[Option<usize>], dropped: &[bool]) -> Vec<Weight> {
  let mut weights = vec![Weight::default(); tree.len()];
  for at in (0..tree.len()).rev() {
    if dropped[at] {
      continue;
    }
    match tree.nodes[at].kind {
      Kind::Text { text, .. } => weights[at].text = text.trim().chars().count(),
      Kind::Element { tag: Tag::A, .. } if tree.attribute(at, Attr::Href).is_some() => {
        weights[at].linked = weights[at].text;
      },
      Kind::Element { .. } => {},
    }
    if let Some(parent) = parents[at] {
      let own = weights[at];
      weights[parent].text += own.text;
      weights[parent].linked += own.linked;
    }
  }
  weights
}

fn surrounds(
  tree: &Tree<'_>,
  parents: &[Option<usize>],
  at: usize,
  weight: Weight,
  whole: usize,
  titles: &[usize],
) -> bool {
  let Some(tag) = tree.tag(at) else {
    return false;
  };
  let holds_title = || titles.iter().any(|&title| title >= at && title < tree.end(at));
  let only_titles_here = || titles.iter().all(|&title| title >= at && title < tree.end(at));
  match tag {
    Tag::Nav | Tag::Button | Tag::Input | Tag::Select | Tag::Textarea => return true,
    Tag::Aside => return weight.plain() * WHOLE <= whole * TOO_MUCH_TO_DROP,
    Tag::Form => return weight.plain() * WHOLE <= whole * TOO_MUCH_TO_DROP && !holds_title(),
    Tag::Footer => return !within_article(tree, parents, at) || weight.linked * 2 > weight.text,
    Tag::Header if !(within_article(tree, parents, at) || (holds_title() && only_titles_here())) => return true,
    Tag::A => return skips_ahead(tree, at),
    Tag::Label => {
      return tree
        .descendants(at)
        .any(|at| matches!(tree.tag(at), Some(Tag::Input | Tag::Select | Tag::Textarea)));
    },
    Tag::Main | Tag::Article | Tag::H1 => return false,
    _ => {},
  }
  if tree.attribute(at, Attr::Consent).is_some() {
    return true;
  }
  let Some(hint) = tree.attribute(at, Attr::Hint) else {
    return false;
  };
  if !names_surroundings(hint) || weight.plain() * WHOLE > whole * TOO_MUCH_TO_DROP {
    return false;
  }
  !holds_title() || !only_titles_here()
}

fn within_article(tree: &Tree<'_>, parents: &[Option<usize>], at: usize) -> bool {
  let mut above = parents[at];
  while let Some(parent) = above {
    if matches!(tree.tag(parent), Some(Tag::Article | Tag::Main)) {
      return true;
    }
    above = parents[parent];
  }
  false
}

/// A link past the navigation, for who hears the page.
fn skips_ahead(tree: &Tree<'_>, at: usize) -> bool {
  let first = tree.descendants(at).find_map(|at| match tree.nodes[at].kind {
    Kind::Text { text, .. } if !text.trim().is_empty() => Some(text.trim()),
    _ => None,
  });
  first.is_some_and(|text| text.len() < 60 && text.get(..5).is_some_and(|start| start.eq_ignore_ascii_case("skip ")))
    && tree.attribute(at, Attr::Href).is_some_and(|url| url.contains('#'))
}

/// Whether a word of a class name or an id says so: `ad-slot` does, `shadow` does not.
fn names_surroundings(hint: &str) -> bool {
  let mut word = String::new();
  let mut was_lower = false;
  for c in hint.chars().chain([' ']) {
    let begins = c.is_ascii_uppercase() && was_lower;
    if (!c.is_ascii_alphabetic() || begins) && !word.is_empty() {
      if SURROUNDINGS.contains(&word.as_str()) {
        return true;
      }
      word.clear();
    }
    if c.is_ascii_alphabetic() {
      word.push(c.to_ascii_lowercase());
    }
    was_lower = c.is_ascii_lowercase();
  }
  false
}

fn choose(tree: &Tree<'_>, weights: &[Weight], dropped: &[bool]) -> Option<usize> {
  let whole = weights.first()?.plain();
  if whole < ENOUGH {
    return None;
  }
  let mut chosen = 0;
  loop {
    let within = tree
      .children(chosen)
      .find(|&child| !dropped[child] && tree.is_block(child) && weights[child].plain() * WHOLE >= whole * NEARLY_ALL);
    match within {
      // One paragraph is not a page, nor one table without what introduces it.
      Some(child)
        if !matches!(
          tree.tag(child),
          Some(Tag::P | Tag::Table | Tag::Pre | Tag::Li | Tag::Tr | Tag::Td)
        ) =>
      {
        chosen = child;
      },
      _ => return Some(chosen),
    }
  }
}
