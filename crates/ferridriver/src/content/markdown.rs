//! A page as Markdown: `CommonMark` with GitHub's tables, tasks and strikethrough.

use std::fmt::Write as _;

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use super::inline::{Inline, Mark, Place, Style, destination, longest_run};
use super::table::Grid;
use super::tree::{Attr, Kind, Tag, Tree};

/// How links are written in Markdown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkStyle {
  /// `[text](url)`.
  #[default]
  Inline,
  /// `[text][1]`, with the URLs listed at the end, each once.
  Reference,
  /// The text alone.
  None,
}

/// What a rendering leaves out and how it writes the rest.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Rendering<'s> {
  pub plain: bool,
  pub links: LinkStyle,
  pub without_images: bool,
  pub max_chars: Option<usize>,
  /// The nodes to leave out with all they hold, by index.
  pub skip: Option<&'s [bool]>,
  /// The page's address, which links to its own headings start with.
  pub url: &'s str,
}

/// What is said where a budget ended the output.
const CUT: &str = "[Cut here: the page goes on]";

/// Render `range` of `tree`, which holds whole subtrees. Answers whether it was cut.
pub(crate) fn render(tree: &Tree<'_>, range: std::ops::Range<usize>, rendering: Rendering<'_>) -> (String, bool) {
  let mut writer = Writer {
    tree,
    rendering,
    inline: Inline::styled(Style {
      plain: rendering.plain,
      references: rendering.links == LinkStyle::Reference,
      ..Style::default()
    }),
    out: String::new(),
    prefix: String::new(),
    last_prefix: 0,
    gap: Gap::Blank,
    gaps: 0,
    marked: None,
    last_list: None,
    term: false,
    heading_link: None,
    code: None,
    references: Vec::new(),
    reference_numbers: FxHashMap::default(),
    counted: 0,
    spent: 0,
    safe_end: 0,
    stopped: false,
  };
  for at in tree.siblings(range) {
    writer.node(at);
  }
  writer.paragraph();
  writer.finish()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gap {
  Line,
  Blank,
}

/// A code block being collected.
#[derive(Debug, Default)]
struct Code {
  text: String,
  /// A block ended: what follows starts a line.
  line_ended: bool,
}

struct Writer<'t, 'a> {
  tree: &'t Tree<'a>,
  rendering: Rendering<'t>,
  inline: Inline,
  out: String,
  /// What every line of the current block starts with.
  prefix: String,
  /// How much of it the last block had.
  last_prefix: usize,
  gap: Gap,
  /// How many gaps were written.
  gaps: usize,
  /// A list marker was just written, and this much of `prefix` with it.
  marked: Option<usize>,
  /// The end of the output when a list ended, and the marker it used.
  last_list: Option<(usize, char)>,
  /// The paragraph so far is a term whose meaning may follow.
  term: bool,
  /// Where the link goes whose heading is still to come.
  heading_link: Option<&'a str>,
  code: Option<Code>,
  references: Vec<&'a str>,
  reference_numbers: FxHashMap<&'a str, usize>,
  /// How much of `out` is counted in `spent`, its length in characters.
  counted: usize,
  spent: usize,
  /// The end of the last block that fits.
  safe_end: usize,
  stopped: bool,
}

impl<'a> Writer<'_, 'a> {
  fn skips(&self, at: usize) -> bool {
    self.rendering.skip.is_some_and(|skip| skip.get(at) == Some(&true))
  }

  fn children(&mut self, at: usize) {
    let tree = self.tree;
    for child in tree.children(at) {
      if self.stopped {
        return;
      }
      self.node(child);
    }
  }

  fn node(&mut self, at: usize) {
    if self.skips(at) {
      return;
    }
    if self.code.is_some() {
      self.code_node(at);
      return;
    }
    match self.tree.nodes[at].kind {
      Kind::Text { text, keeps_space } => {
        if keeps_space {
          self.inline.lines(text);
        } else {
          self.inline.text(text);
        }
      },
      Kind::Element { tag, block, apart, .. } => {
        if apart {
          self.inline.space();
        }
        // A link's text is one run, whatever boxes it is laid out in.
        if block && !self.inline.in_link() && !tag.is_text() {
          self.block(at, tag);
        } else if block && !tag.is_text() {
          self.inline.space();
          self.element(at, tag);
          self.inline.space();
        } else {
          self.element(at, tag);
        }
        if apart {
          self.inline.space();
        }
      },
    }
  }

  fn block(&mut self, at: usize, tag: Tag) {
    let style = self.inline.style;
    if style.place != Place::Paragraph {
      if !self.inline.is_waiting() {
        self.inline.line_break();
      }
      self.element(at, tag);
      self.inline.line_break();
      return;
    }
    // A meaning goes on the line of its term, and a box on that of its text.
    let explains = tag == Tag::Dd && std::mem::take(&mut self.term);
    if !explains && !self.inline.is_waiting() {
      self.paragraph();
    }
    if explains && !self.inline.is_empty() {
      self.inline.explain();
    }
    self.element(at, tag);
    if tag == Tag::Dt {
      self.term = true;
    } else {
      self.paragraph();
    }
  }

  fn element(&mut self, at: usize, tag: Tag) {
    let in_line = self.inline.in_link() || self.inline.style.place != Place::Paragraph;
    match tag {
      Tag::Strong | Tag::B | Tag::Dt | Tag::Summary => self.with_mark(at, Mark::Strong),
      Tag::Em | Tag::I => self.with_mark(at, Mark::Em),
      Tag::Del | Tag::S | Tag::Strike => self.with_mark(at, Mark::Del),
      Tag::A => self.link(at),
      Tag::Img => self.image(at),
      Tag::Code | Tag::Kbd | Tag::Samp => self.inline_code(at),
      Tag::Source => self.source(at),
      Tag::Pre if in_line => self.inline_code(at),
      Tag::Br => {
        if self.inline.line_break() {
          self.paragraph();
        }
      },
      Tag::Sup | Tag::Sub => self.raised(at, tag),
      Tag::Q => {
        self.inline.raw("\u{201c}");
        self.children(at);
        self.inline.raw("\u{201d}");
      },
      Tag::Rt => {
        self.inline.raw("(");
        self.children(at);
        self.inline.raw(")");
      },
      Tag::Math => self.formula(at),
      Tag::Video | Tag::Audio => self.media(at, tag),
      Tag::Input => match self.tree.attribute(at, Attr::Checked) {
        Some(checked) => self.inline.task(checked == "1"),
        None => self.children(at),
      },
      _ if in_line => self.children(at),
      Tag::H1 | Tag::H2 | Tag::H3 | Tag::H4 | Tag::H5 | Tag::H6 => self.heading(at, tag),
      Tag::Ul | Tag::Ol | Tag::Menu => self.list(at, tag),
      Tag::Li => {
        self.item(at, "- ");
      },
      Tag::Blockquote => self.quote(at),
      Tag::Pre => self.code_block(at),
      Tag::Table => self.table(at),
      Tag::Hr => {
        self.paragraph();
        if !self.rendering.plain {
          self.line_start();
          self.out.push_str("---");
          self.block_end();
        }
      },
      _ => self.children(at),
    }
  }

  // ── Inline ────────────────────────────────────────────────────────────

  fn with_mark(&mut self, at: usize, mark: Mark) {
    let opened = self.inline.open_mark(mark);
    self.children(at);
    if opened {
      self.inline.close_mark();
    }
  }

  fn link(&mut self, at: usize) {
    let url = self.tree.attribute(at, Attr::Href);
    let label = self.tree.attribute(at, Attr::Label);
    let Some(url) = url.filter(|_| !self.rendering.plain && self.rendering.links != LinkStyle::None) else {
      self.children(at);
      return;
    };
    if self.inline.in_link() || self.inline.style.place == Place::Line && self.goes_to_this_page(url) {
      if !self.is_permalink(at) {
        self.children(at);
      }
      return;
    }
    // A card: the link goes on its heading, and the rest reads as what it is.
    if self.has_heading(at) && self.inline.style.place == Place::Paragraph {
      self.paragraph();
      let outer = self.heading_link.replace(url);
      self.children(at);
      self.heading_link = outer;
      self.paragraph();
      return;
    }
    self.linked(url, label, |writer| writer.children(at));
  }

  fn linked(&mut self, url: &'a str, label: Option<&str>, content: impl FnOnce(&mut Self)) {
    self.inline.open_link();
    content(self);
    if !self.inline.link_has_text()
      && let Some(label) = label
    {
      self.inline.text(label);
    }
    let target = if self.rendering.links == LinkStyle::Reference {
      let next = self.references.len() + 1;
      let number = *self.reference_numbers.entry(url).or_insert(next);
      if number == next {
        self.references.push(url);
        self.spent += url.len();
      }
      format!("[{number}]")
    } else {
      format!("({})", destination(url))
    };
    self.inline.close_link(url, &target);
  }

  fn has_heading(&self, at: usize) -> bool {
    self
      .tree
      .descendants(at)
      .any(|at| self.tree.tag(at).is_some_and(|tag| tag.heading_level().is_some()) && !self.skips(at))
  }

  fn goes_to_this_page(&self, url: &str) -> bool {
    let page = self.rendering.url.split('#').next().unwrap_or_default();
    !page.is_empty() && url.strip_prefix(page).is_some_and(|rest| rest.starts_with('#'))
  }

  /// The sign beside a heading that links to it, and says nothing.
  fn is_permalink(&self, at: usize) -> bool {
    self.tree.descendants(at).all(|at| match self.tree.nodes[at].kind {
      Kind::Text { text, .. } => text
        .trim()
        .chars()
        .all(|c| matches!(c, '#' | '¶' | '§' | '🔗' | '\u{200b}')),
      Kind::Element { .. } => true,
    })
  }

  fn image(&mut self, at: usize) {
    let alt = self.tree.attribute(at, Attr::Label).unwrap_or_default();
    match self.tree.attribute(at, Attr::Href) {
      Some(url) if !self.rendering.plain && !self.rendering.without_images => self.inline.image(alt, url),
      // Its text still tells what a link around it goes to.
      _ if !self.rendering.without_images || self.inline.in_link() => self.inline.text(alt),
      _ => {},
    }
  }

  fn media(&mut self, at: usize, tag: Tag) {
    if let (Some(url), LinkStyle::Inline | LinkStyle::Reference, false) = (
      self.tree.attribute(at, Attr::Href),
      self.rendering.links,
      self.rendering.plain || self.rendering.without_images,
    ) {
      let named = self.tree.attribute(at, Attr::Label);
      let label = named.unwrap_or(if tag == Tag::Video { "Video" } else { "Audio" });
      self.linked(url, Some(label), |_| {});
    }
  }

  fn inline_code(&mut self, at: usize) {
    // `<code><a>name</a></code>` is a link whose text is code.
    let mut children = self.tree.children(at);
    if let (Some(only), None) = (children.next(), children.next())
      && self.tree.tag(only) == Some(Tag::A)
      && !self.inline.in_link()
      && !self.rendering.plain
      && self.rendering.links != LinkStyle::None
      && let Some(url) = self.tree.attribute(only, Attr::Href)
    {
      let code = self.collect_text(only);
      self.linked(url, None, |writer| writer.inline.code(&code));
      return;
    }
    let code = self.collect_text(at);
    if code.starts_with(char::is_whitespace) {
      self.inline.space();
    }
    self.inline.code(&code);
    if code.ends_with(char::is_whitespace) {
      self.inline.space();
    }
  }

  fn collect_text(&self, at: usize) -> String {
    let mut text = String::new();
    for at in self.tree.descendants(at) {
      match self.tree.nodes[at].kind {
        Kind::Text { text: more, .. } => text.push_str(more),
        Kind::Element { tag: Tag::Br, .. } => text.push(' '),
        Kind::Element { .. } => {},
      }
    }
    text
  }

  fn raised(&mut self, at: usize, tag: Tag) {
    let links = self.tree.descendants(at).any(|at| self.tree.tag(at) == Some(Tag::A));
    if links || self.rendering.plain || self.tree.end(at) == at + 1 {
      self.children(at);
      return;
    }
    let name = if tag == Tag::Sup { "sup" } else { "sub" };
    self.inline.raw(&format!("<{name}>"));
    self.children(at);
    self.inline.raw(&format!("</{name}>"));
  }

  fn formula(&mut self, at: usize) {
    let formula = self.collect_text(at);
    let fence = match (self.rendering.plain, self.tree.attribute(at, Attr::Display)) {
      (true, _) => "",
      (_, Some(_)) => "$$",
      _ => "$",
    };
    self.inline.raw(&format!("{fence}{}{fence}", formula.trim()));
  }

  // ── Blocks ────────────────────────────────────────────────────────────

  /// Begin the line a block starts on.
  fn line_start(&mut self) {
    if let Some(covered) = self.marked.take() {
      self.out.push_str(self.prefix.get(covered..).unwrap_or_default());
      return;
    }
    if !self.out.is_empty() {
      self.out.push('\n');
      if self.gap == Gap::Blank {
        // Between two quotes, or before one, the gap is not part of it.
        let shared = self.prefix.len().min(self.last_prefix);
        self
          .out
          .push_str(self.prefix.get(..shared).unwrap_or_default().trim_end());
        self.out.push('\n');
        self.gaps += 1;
      }
    }
    self.out.push_str(&self.prefix);
  }

  /// A block is complete: the output may be cut here, and is when it no longer fits.
  fn block_end(&mut self) {
    self.gap = Gap::Blank;
    self.last_prefix = self.prefix.len();
    self.spent += self.out.get(self.counted..).unwrap_or_default().chars().count();
    self.counted = self.out.len();
    let Some(most) = self.rendering.max_chars else {
      return;
    };
    if self.spent <= most {
      self.safe_end = self.out.len();
      return;
    }
    self.stopped = true;
    if self.safe_end > 0 {
      self.out.truncate(self.safe_end);
      return;
    }
    // Not one block fits, so part of the first is better than nothing.
    let end = self.out.char_indices().nth(most).map_or(self.out.len(), |(at, _)| at);
    let end = self
      .out
      .get(..end)
      .and_then(|fits| fits.rfind(char::is_whitespace))
      .unwrap_or(end);
    self.out.truncate(end);
  }

  fn paragraph(&mut self) {
    if self.inline.style.place != Place::Paragraph || self.stopped {
      return;
    }
    self.term = false;
    let task = self.inline.is_task();
    let Some(text) = self.inline.finish() else {
      return;
    };
    let in_item = self.marked.is_some();
    self.line_start();
    for (at, line) in text.split('\n').enumerate() {
      if at > 0 {
        self.out.push('\n');
        self.out.push_str(&self.prefix);
      }
      let as_it_is = self.rendering.plain || (task && at == 0);
      let misleads = start_that_misleads(line, in_item && at == 0).filter(|_| !as_it_is);
      let (start, rest) = misleads.and_then(|at| line.split_at_checked(at)).unwrap_or((line, ""));
      self.out.push_str(start);
      if !rest.is_empty() {
        self.out.push('\\');
        self.out.push_str(rest);
      }
    }
    self.block_end();
  }

  fn heading(&mut self, at: usize, tag: Tag) {
    self.paragraph();
    let text = self.run_on_one_line(|writer| match writer.heading_link.take() {
      Some(url) => writer.linked(url, None, |writer| writer.children(at)),
      None => writer.children(at),
    });
    let Some(mut text) = text else {
      return;
    };
    self.line_start();
    if !self.rendering.plain {
      self
        .out
        .extend(std::iter::repeat_n('#', tag.heading_level().unwrap_or(6)));
      self.out.push(' ');
      // Trailing signs close a heading and vanish.
      if text.ends_with('#') {
        text.insert(text.len() - 1, '\\');
      }
    }
    self.out.push_str(&text);
    self.block_end();
  }

  fn run_on_one_line(&mut self, content: impl FnOnce(&mut Self)) -> Option<String> {
    let style = Style {
      place: Place::Line,
      ..self.inline.style
    };
    let outer = std::mem::replace(&mut self.inline, Inline::styled(style));
    content(self);
    let text = self.inline.finish();
    self.inline = outer;
    text
  }

  fn quote(&mut self, at: usize) {
    self.paragraph();
    let kept = self.prefix.len();
    self.prefix.push_str(if self.rendering.plain { "" } else { "> " });
    self.children(at);
    self.paragraph();
    self.prefix.truncate(kept);
    self.last_prefix = kept;
  }

  fn list(&mut self, at: usize, tag: Tag) {
    self.paragraph();
    let ordered = tag == Tag::Ol;
    let mut number = self.tree.number(at, Attr::Number).unwrap_or(1).clamp(0, 999_999_999);
    // Two lists in a row are two only when their marks differ.
    let follows = |mark| self.last_list == Some((self.out.len(), mark));
    let mark = match (ordered, follows('-'), follows('.')) {
      (true, _, true) => ')',
      (true, ..) => '.',
      (false, true, _) => '*',
      (false, ..) => '-',
    };
    let mut width = 2;
    let mut first = true;
    let tree = self.tree;
    for child in tree.children(at) {
      if self.stopped || self.skips(child) {
        continue;
      }
      if tree.tag(child) == Some(Tag::Li) {
        let marker = if ordered {
          number = tree.number(child, Attr::Number).unwrap_or(number).clamp(0, 999_999_999);
          format!("{number}{mark} ")
        } else {
          format!("{mark} ")
        };
        width = marker.len();
        if self.item(child, &marker) {
          number += 1;
          first = false;
        }
      } else {
        // Not an item, so it goes on with the one before it.
        let kept = self.prefix.len();
        if !first {
          self.prefix.extend(std::iter::repeat_n(' ', width));
        }
        self.node(child);
        self.paragraph();
        self.prefix.truncate(kept);
        self.last_prefix = self.last_prefix.min(kept);
      }
    }
    self.last_list = Some((self.out.len(), mark));
    self.gap = Gap::Blank;
  }

  /// One item of a list. Answers whether it said anything.
  fn item(&mut self, at: usize, marker: &str) -> bool {
    self.paragraph();
    let (start, gap, gaps, covered, prefix) = (self.out.len(), self.gap, self.gaps, self.marked, self.prefix.len());
    self.line_start();
    self.out.push_str(marker);
    self.prefix.extend(std::iter::repeat_n(' ', marker.len()));
    self.marked = Some(self.prefix.len());
    let before = self.gaps;
    let tree = self.tree;
    for child in tree.children(at) {
      if self.stopped {
        break;
      }
      // A list under one paragraph belongs to it.
      if self.is_list(child) {
        self.paragraph();
        if self.gaps == before {
          self.gap = Gap::Line;
        }
      }
      self.node(child);
    }
    self.paragraph();
    self.prefix.truncate(prefix);
    self.last_prefix = self.last_prefix.min(prefix);
    if self.marked.take().is_some() {
      self.out.truncate(start);
      (self.gap, self.gaps, self.marked) = (gap, gaps, covered);
      return false;
    }
    if self.gaps == before {
      self.gap = Gap::Line;
    }
    true
  }

  /// Whether the child of an item is a list, or a box around nothing else.
  fn is_list(&self, at: usize) -> bool {
    match self.tree.tag(at) {
      Some(tag) if tag.is_list() => true,
      Some(Tag::Div) => {
        let mut children = self.tree.children(at);
        matches!((children.next(), children.next()), (Some(only), None) if self.is_list(only))
      },
      _ => false,
    }
  }

  // ── Code ──────────────────────────────────────────────────────────────

  fn code_node(&mut self, at: usize) {
    match self.tree.nodes[at].kind {
      Kind::Text { text, .. } => {
        let Some(code) = &mut self.code else { return };
        let mut text = text;
        if std::mem::take(&mut code.line_ended) && !text.is_empty() {
          code.text.push('\n');
          text = text.strip_prefix('\r').unwrap_or(text);
        }
        code.text.extend(text.chars().map(|c| if c == '\r' { '\n' } else { c }));
      },
      Kind::Element { tag: Tag::Br, .. } => {
        if let Some(code) = &mut self.code {
          code.line_ended = false;
          code.text.push('\n');
        }
      },
      Kind::Element { block, tag, .. } => {
        let lines = block || tag == Tag::Tr;
        let start = |code: &mut Code| {
          if lines && !code.text.is_empty() && !code.text.ends_with('\n') {
            code.line_ended = true;
          }
        };
        if let Some(code) = &mut self.code {
          start(code);
        }
        self.children(at);
        if let Some(code) = &mut self.code {
          start(code);
        }
      },
    }
  }

  fn code_block(&mut self, at: usize) {
    self.paragraph();
    // Text a page lays out in a table or marks up with headings is not code.
    let outer = self.code.replace(Code::default());
    let language = self.language(at);
    self.children(at);
    let Some(code) = std::mem::replace(&mut self.code, outer) else {
      return;
    };
    let text = code.text.trim_end();
    let text = text.trim_start_matches('\n');
    if text.trim().is_empty() {
      return;
    }
    let fence = "`".repeat(longest_run(text, '`').max(2) + 1);
    self.line_start();
    if !self.rendering.plain {
      self.out.push_str(&fence);
      self.out.push_str(language.unwrap_or_default());
      self.out.push('\n');
      self.out.push_str(&self.prefix);
    }
    // Long code is cut at a line, and its fence still closes.
    let room = self
      .rendering
      .max_chars
      .map(|most| most.saturating_sub(self.spent + 2 * fence.len() + 32));
    let mut written = 0;
    let mut cut = false;
    for (at, line) in text.split('\n').enumerate() {
      written += line.chars().count() + 1;
      if at > 0 && room.is_some_and(|room| written > room) {
        cut = true;
        break;
      }
      if at > 0 {
        self.out.push('\n');
        self.out.push_str(if line.is_empty() {
          self.prefix.trim_end()
        } else {
          &self.prefix
        });
      }
      self.out.push_str(line);
    }
    if !self.rendering.plain {
      self.out.push('\n');
      self.out.push_str(&self.prefix);
      self.out.push_str(&fence);
    }
    self.block_end();
    self.stopped |= cut;
  }

  fn language(&self, at: usize) -> Option<&'a str> {
    let own = self.tree.attribute(at, Attr::Language);
    own
      .or_else(|| {
        self
          .tree
          .children(at)
          .find(|&child| self.tree.tag(child) == Some(Tag::Code))
          .and_then(|code| self.tree.attribute(code, Attr::Language))
      })
      .filter(|language| !language.contains(['`', ' ']))
  }

  /// A document that is text, as it is: Markdown stays the Markdown it was.
  fn source(&mut self, at: usize) {
    let text = self.collect_text(at).replace('\r', "\n");
    let text = text.trim_end();
    if !text.is_empty() {
      self.line_start();
      self.out.push_str(text);
      self.block_end();
    }
  }

  // ── Tables ────────────────────────────────────────────────────────────

  fn table(&mut self, at: usize) {
    self.paragraph();
    let Some(grid) = Grid::of(self.tree, at, self.rendering.skip) else {
      self.children(at);
      return;
    };
    if let Some(caption) = grid.caption {
      self.children(caption);
      self.paragraph();
    }
    let style = Style {
      place: Place::Cell,
      ..self.inline.style
    };
    let mut rows = Vec::with_capacity(grid.rows.len());
    for row in &grid.rows {
      let mut cells = Vec::with_capacity(row.len());
      for cell in row {
        let outer = std::mem::replace(&mut self.inline, Inline::styled(style));
        if let Some(cell) = *cell {
          self.children(cell);
        }
        cells.push(self.inline.finish().unwrap_or_default());
        self.inline = outer;
      }
      rows.push(cells);
    }
    let mut lines: Vec<String> = Vec::with_capacity(rows.len() + 2);
    if self.rendering.plain {
      lines.extend(rows.iter().map(|row| row.join("\t").replace("<br>", " ")));
    } else {
      let line = |row: &Vec<String>| format!("| {} |", row.join(" | "));
      let nameless = vec![String::new(); grid.columns];
      let (header, body) = rows.split_at(grid.header_rows);
      lines.push(line(header.first().unwrap_or(&nameless)));
      lines.push(format!("|{}", " --- |".repeat(grid.columns)));
      lines.extend(body.iter().map(line));
    }
    self.line_start();
    let head = if self.rendering.plain { 1 } else { 3 };
    for (at, line) in lines.iter().enumerate() {
      if self.stopped {
        return;
      }
      if at > 0 {
        self.out.push('\n');
        self.out.push_str(&self.prefix);
      }
      self.out.push_str(line);
      if at + 1 >= head {
        self.block_end();
      }
    }
    if !self.stopped {
      self.block_end();
    }
  }

  // ── The end ───────────────────────────────────────────────────────────

  fn finish(mut self) -> (String, bool) {
    let cut = self.stopped || self.tree.truncated;
    let mut out = std::mem::take(&mut self.out);
    if cut {
      out.push_str("\n\n");
      out.push_str(CUT);
    }
    if !self.references.is_empty() {
      out.push('\n');
      for (at, url) in self.references.iter().enumerate() {
        let _ = write!(out, "\n[{}]: {}", at + 1, destination(url));
      }
    }
    (out, cut)
  }
}

impl Tag {
  /// Elements that stay in their paragraph even when laid out as boxes.
  fn is_text(self) -> bool {
    matches!(self, Self::Br | Self::Rt | Self::Math | Self::Sup | Self::Sub | Self::Q)
  }
}

fn only(bytes: &[u8], allowed: &[u8]) -> bool {
  bytes.iter().all(|byte| allowed.contains(byte))
}

/// Where in a line of text the character is that would make it start something else, such
/// as a list, were it not escaped.
fn start_that_misleads(line: &str, in_item: bool) -> Option<usize> {
  let bytes = line.as_bytes();
  let then_space = |at: usize| bytes.get(at).is_none_or(|byte| *byte == b' ');
  let misleads = match bytes.first()? {
    b'#' => then_space(bytes.iter().take_while(|byte| **byte == b'#').count()),
    b'>' => true,
    b'+' | b'*' => then_space(1),
    b'-' => then_space(1) || only(bytes, b"- |:"),
    b'=' => only(bytes, b"= "),
    b':' | b'|' => only(bytes, b"-:| "),
    b'~' => bytes.starts_with(b"~~~"),
    b'[' => {
      in_item
        && matches!(
          bytes,
          [b'[', b' ' | b'x' | b'X', b']'] | [b'[', b' ' | b'x' | b'X', b']', b' ', ..]
        )
    },
    b'0'..=b'9' => {
      let digits = bytes.iter().take_while(|byte| byte.is_ascii_digit()).count();
      let lists = digits <= 9 && matches!(bytes.get(digits), Some(b'.' | b')')) && then_space(digits + 1);
      return lists.then_some(digits);
    },
    _ => false,
  };
  misleads.then_some(0)
}
