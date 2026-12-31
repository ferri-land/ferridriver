//! One paragraph's worth of Markdown: white space, escapes, emphasis and links.

use std::fmt::Write as _;

/// A mark around a run of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mark {
  Strong,
  Em,
  Del,
}

impl Mark {
  fn markdown(self) -> &'static str {
    match self {
      Self::Strong => "**",
      Self::Em => "*",
      Self::Del => "~~",
    }
  }

  fn html(self) -> &'static str {
    match self {
      Self::Strong => "strong",
      Self::Em => "em",
      Self::Del => "del",
    }
  }
}

#[derive(Debug, Clone, Copy)]
enum Opened {
  Mark(Mark),
  Link,
}

/// Something open, whose mark waits for the text it goes before: white space ahead of
/// the text belongs outside.
#[derive(Debug)]
struct Pending {
  what: Opened,
  /// Where the mark was written, and what stood before it.
  written: Option<(usize, Option<char>)>,
}

/// A closed mark that is right or wrong depending on what comes next.
#[derive(Debug)]
struct Closed {
  mark: Mark,
  open_at: usize,
  close_at: usize,
  before: Option<char>,
}

/// What the text is part of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Place {
  #[default]
  Paragraph,
  /// A heading, which is one line.
  Line,
  /// A table's cell, where a line cannot end.
  Cell,
}

/// How the text around it is written.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Style {
  /// No markup at all.
  pub plain: bool,
  pub place: Place,
  /// Where `[1]` would mean a link defined at the end.
  pub references: bool,
}

impl Style {
  pub(super) fn in_cell(self) -> bool {
    self.place == Place::Cell
  }
}

#[derive(Debug, Default)]
pub(super) struct Inline {
  pub style: Style,
  out: String,
  pending_space: bool,
  open: Vec<Pending>,
  closed: Vec<Closed>,
  /// The length `out` had when something was put ahead of text still to come.
  glued: Option<usize>,
  /// The length `out` had when a link ended.
  link_end: usize,
  /// Whether what is here is a task's box, not text that looks like one.
  task: bool,
}

impl Inline {
  pub(super) fn styled(style: Style) -> Self {
    Self {
      style,
      ..Self::default()
    }
  }

  pub(super) fn is_empty(&self) -> bool {
    self.out.is_empty()
  }

  pub(super) fn is_task(&self) -> bool {
    self.task
  }

  /// Whether nothing was said since something was put ahead of it.
  pub(super) fn is_waiting(&self) -> bool {
    self.glued == Some(self.out.len())
  }

  /// White space, which shows once and only between things.
  pub(super) fn space(&mut self) {
    self.pending_space = true;
  }

  pub(super) fn text(&mut self, text: &str) {
    let mut rest = text;
    while !rest.is_empty() {
      let (word, after) = rest.split_at(rest.find(is_space).unwrap_or(rest.len()));
      if word.is_empty() {
        self.pending_space = true;
        rest = rest.trim_start_matches(is_space);
      } else {
        self.word(word, after.chars().next());
        rest = after;
      }
    }
  }

  /// Text whose line feeds show.
  pub(super) fn lines(&mut self, text: &str) {
    for (at, line) in text.split(['\r', '\n']).enumerate() {
      if at > 0 {
        self.line_break();
      }
      self.text(line);
    }
  }

  fn word(&mut self, word: &str, following: Option<char>) {
    let Some(first) = word.chars().next() else {
      return;
    };
    self.begin(first);
    if self.style.plain {
      self.out.push_str(word);
      return;
    }
    if !word.bytes().any(|byte| b"`\\*_~[]<&|".contains(&byte)) && first != '(' {
      self.out.push_str(word);
      return;
    }
    if first == '(' && self.out.ends_with(']') && !self.out.ends_with("\\]") {
      self.out.push('\\');
    }
    let mut previous = self.out.chars().next_back();
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
      let after = chars.as_str();
      let next = after.chars().next().or(following);
      if self.needs_escape(c, previous, next, after) {
        self.out.push('\\');
      }
      self.out.push(c);
      previous = Some(c);
    }
  }

  fn needs_escape(&self, c: char, previous: Option<char>, next: Option<char>, after: &str) -> bool {
    let spaced = |c: Option<char>| c.is_none_or(char::is_whitespace);
    match c {
      '`' => true,
      // A mark may still come between it and the space after it.
      '\\' => next.is_none_or(|next| next.is_ascii_punctuation() || is_space(next)),
      // Standing alone it marks nothing; at the start of a line the line says so.
      '*' => self.in_mark() || !(spaced(previous) && next.is_some_and(char::is_whitespace)),
      '_' => {
        let inside = previous.is_some_and(char::is_alphanumeric) && next.is_some_and(char::is_alphanumeric);
        let alone = spaced(previous) && next.is_some_and(char::is_whitespace);
        !(inside || alone)
      },
      '~' => self.in_mark() || !(spaced(previous) && next.is_some_and(char::is_alphanumeric)),
      '[' => self.style.references,
      ']' => self.style.references || matches!(next, Some('(' | '[' | ':')),
      '<' => next.is_none_or(|next| next.is_ascii_alphabetic() || matches!(next, '/' | '!' | '?')),
      '&' => next.is_none_or(|next| next == '#' || next.is_ascii_alphabetic()) && could_be_entity(after),
      '|' => self.style.in_cell(),
      _ => false,
    }
  }

  /// Something written as it is, `first` being what a mark before it would touch.
  pub(super) fn raw(&mut self, text: &str) {
    if let Some(first) = text.chars().next() {
      self.begin(first);
      self.out.push_str(text);
    }
  }

  /// The box of a task, or of a choice in a line of text.
  pub(super) fn task(&mut self, done: bool) {
    self.task |= self.out.is_empty();
    self.lead(if done { "[x] " } else { "[ ] " });
  }

  /// What goes between a term and its meaning.
  pub(super) fn explain(&mut self) {
    self.pending_space = false;
    self.lead(": ");
  }

  /// Something put before the text it is about, which is still to come.
  fn lead(&mut self, text: &str) {
    self.raw(text);
    self.pending_space = false;
    self.glued = Some(self.out.len());
  }

  /// White space and opening marks that were waiting for something to say.
  fn begin(&mut self, first: char) {
    if std::mem::take(&mut self.pending_space) && !self.out.is_empty() && !self.out.ends_with([' ', '\n']) {
      self.settle(Some(' '));
      self.out.push(' ');
    } else if self.open.iter().all(|pending| pending.written.is_some()) {
      self.settle(Some(first));
    }
    for at in 0..self.open.len() {
      if self.open[at].written.is_some() {
        continue;
      }
      match self.open[at].what {
        Opened::Mark(mark) => {
          // `**a****b**` is neither: the second run goes on from the first.
          if let Some(last) = self.closed.last()
            && last.mark == mark
            && last.close_at + mark.markdown().len() == self.out.len()
          {
            self.open[at].written = Some((last.open_at, last.before));
            self.out.truncate(last.close_at);
            self.closed.pop();
            continue;
          }
          // Runs of `*` that touch are read as one, by what is around all of it.
          self.settle(Some(if mark == Mark::Del { '~' } else { first }));
          let before = self.out.trim_end_matches('*').chars().next_back();
          self.open[at].written = Some((self.out.len(), before));
          self.out.push_str(mark.markdown());
        },
        Opened::Link => {
          self.settle(Some('['));
          if self.out.ends_with('!') && !self.out.ends_with("\\!") {
            self.out.insert(self.out.len() - 1, '\\');
          }
          let before = self.out.chars().next_back();
          self.open[at].written = Some((self.out.len(), before));
          self.out.push('[');
        },
      }
    }
  }

  /// Now that `next` is known, write as HTML the marks that would not be read as marks:
  /// one between a letter and a punctuation mark does not open or close anything.
  fn settle(&mut self, next: Option<char>) {
    while let Some(closed) = self.closed.pop() {
      let mark = closed.mark.markdown();
      let inside = self
        .out
        .get(closed.open_at + mark.len()..closed.close_at)
        .unwrap_or_default();
      let first = inside.trim_start_matches('*').chars().next();
      let last = inside.trim_end_matches('*').chars().next_back();
      let opens = first.is_some_and(|first| touches(closed.before, first));
      let closes = last.is_some_and(|last| touches(next, last));
      if !(opens && closes) {
        let tag = closed.mark.html();
        self
          .out
          .replace_range(closed.close_at..closed.close_at + mark.len(), &format!("</{tag}>"));
        self
          .out
          .replace_range(closed.open_at..closed.open_at + mark.len(), &format!("<{tag}>"));
        // Whatever closed inside this one moved with it, and touches the same `next`.
        let shift = tag.len() + 2 - mark.len();
        for other in self.closed.iter_mut().filter(|other| other.open_at > closed.open_at) {
          other.open_at += shift;
          other.close_at += shift;
        }
      }
    }
  }

  /// Whether the mark opened: one inside itself says nothing new.
  pub(super) fn open_mark(&mut self, mark: Mark) -> bool {
    let nested = self
      .open
      .iter()
      .any(|pending| matches!(pending.what, Opened::Mark(open) if open == mark));
    if nested || self.style.plain {
      return false;
    }
    self.open.push(Pending {
      what: Opened::Mark(mark),
      written: None,
    });
    true
  }

  pub(super) fn close_mark(&mut self) {
    if let Some(Pending {
      what: Opened::Mark(mark),
      written: Some((open_at, before)),
    }) = self.open.pop()
    {
      self.close_at_end(mark, open_at, before);
    }
  }

  fn close_at_end(&mut self, mark: Mark, open_at: usize, before: Option<char>) {
    self
      .closed
      .retain(|closed| closed.close_at + closed.mark.markdown().len() == self.out.len());
    self.closed.push(Closed {
      mark,
      open_at,
      close_at: self.out.len(),
      before,
    });
    self.out.push_str(mark.markdown());
  }

  fn in_mark(&self) -> bool {
    self.open.iter().any(|pending| matches!(pending.what, Opened::Mark(_)))
  }

  pub(super) fn in_link(&self) -> bool {
    self.open.iter().any(|pending| matches!(pending.what, Opened::Link))
  }

  pub(super) fn open_link(&mut self) {
    // Two links that touch are two, which a page tells by their margins.
    self.pending_space |= self.link_end > 0 && self.link_end == self.out.len();
    self.open.push(Pending {
      what: Opened::Link,
      written: None,
    });
  }

  /// Whether anything was said since the link opened.
  pub(super) fn link_has_text(&self) -> bool {
    self.open.last().is_some_and(|pending| pending.written.is_some())
  }

  /// The end of the link, going to `target`: what follows its text.
  pub(super) fn close_link(&mut self, url: &str, target: &str) {
    let Some(Pending {
      written: Some((open_at, _)),
      ..
    }) = self.open.pop()
    else {
      return;
    };
    self.settle(Some(']'));
    if self.out.get(open_at + 1..) == Some(url) && !self.style.in_cell() && url.starts_with("http") {
      let autolink = format!("<{url}>");
      self.out.replace_range(open_at.., &autolink);
    } else {
      self.out.push(']');
      self.out.push_str(target);
    }
    self.link_end = self.out.len();
  }

  pub(super) fn code(&mut self, code: &str) {
    let code = code.split_whitespace().collect::<Vec<_>>().join(" ");
    if code.is_empty() {
      return;
    }
    if self.style.plain {
      self.raw(&code);
      return;
    }
    let code = if self.style.in_cell() {
      code.replace('|', "\\|")
    } else {
      code
    };
    let fence = "`".repeat(longest_run(&code, '`') + 1);
    // Two spans that touch would read as one.
    if !self.pending_space && self.out.ends_with('`') && !self.out.ends_with("\\`") {
      self.pending_space = true;
    }
    if code.starts_with('`') || code.ends_with('`') {
      self.raw(&format!("{fence} {code} {fence}"));
    } else {
      self.raw(&format!("{fence}{code}{fence}"));
    }
  }

  pub(super) fn image(&mut self, alt: &str, url: &str) {
    self.raw("!");
    let mut text = Self::styled(Style {
      references: true,
      ..self.style
    });
    text.text(alt);
    let _ = write!(
      self.out,
      "[{}]({})",
      text.finish().unwrap_or_default(),
      destination(url)
    );
  }

  /// A line that ends here. Answers whether the paragraph should: two in a row are a gap.
  pub(super) fn line_break(&mut self) -> bool {
    self.pending_space = false;
    if self.out.is_empty() {
      return false;
    }
    if self.style.in_cell() {
      if !self.out.ends_with("<br>") {
        self.settle(Some('<'));
        self.out.push_str("<br>");
      }
      return false;
    }
    if self.style.place == Place::Line || self.in_link() {
      self.pending_space = true;
      return false;
    }
    if self.out.ends_with('\n') {
      return true;
    }
    self.settle(None);
    self.out.push_str(if self.style.plain { "\n" } else { "  \n" });
    false
  }

  /// The paragraph, leaving what is open to go on in the next one.
  pub(super) fn finish(&mut self) -> Option<String> {
    let mut reopened = Vec::new();
    while let Some(pending) = self.open.pop() {
      match (pending.what, pending.written) {
        (Opened::Mark(mark), Some((open_at, before))) => self.close_at_end(mark, open_at, before),
        (Opened::Link, Some((open_at, _))) => {
          self.out.remove(open_at);
        },
        (_, None) => {},
      }
      reopened.push(Pending {
        what: pending.what,
        written: None,
      });
    }
    reopened.reverse();
    self.open = reopened;
    self.settle(None);
    self.closed.clear();
    self.pending_space = false;
    self.glued = None;
    self.link_end = 0;
    self.task = false;
    let mut out = std::mem::take(&mut self.out);
    loop {
      let kept = out.trim_end().len();
      out.truncate(kept);
      if self.style.in_cell() && out.ends_with("<br>") {
        out.truncate(kept - "<br>".len());
      } else {
        break;
      }
    }
    (!out.is_empty()).then_some(out)
  }
}

/// Whether a mark between `outside` and `inside` reads as one.
fn touches(outside: Option<char>, inside: char) -> bool {
  !is_punctuation(inside) || outside.is_none_or(|outside| outside.is_whitespace() || is_punctuation(outside))
}

/// `CommonMark`'s punctuation: the categories P and S of Unicode.
fn is_punctuation(c: char) -> bool {
  if c.is_ascii() {
    c.is_ascii_punctuation()
  } else {
    !c.is_alphanumeric() && !c.is_whitespace() && !unicode_mark(c)
  }
}

/// Marks that combine with the letter before them, and joiners: letters to a reader.
fn unicode_mark(c: char) -> bool {
  matches!(u32::from(c),
    0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670
    | 0x06D6..=0x06ED | 0x0900..=0x0903 | 0x093A..=0x094F | 0x0E31..=0x0E3A | 0x0E47..=0x0E4E
    | 0x200B..=0x200F | 0x20D0..=0x20FF | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0xE0100..=0xE01EF)
}

/// White space that means only that there is some.
pub(super) fn is_space(c: char) -> bool {
  matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}' | '\u{a0}')
}

pub(super) fn longest_run(text: &str, of: char) -> usize {
  let mut longest = 0;
  let mut run = 0;
  for c in text.chars() {
    run = if c == of { run + 1 } else { 0 };
    longest = longest.max(run);
  }
  longest
}

/// Whether what comes after an `&` makes one of the two, or may go on to.
fn could_be_entity(after: &str) -> bool {
  let rest = after.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '#');
  rest.is_empty() || (rest.len() < after.len() && rest.starts_with(';'))
}

/// A URL where a link's goes.
pub(super) fn destination(url: &str) -> String {
  let mut out = String::with_capacity(url.len());
  let balanced = {
    let mut depth = 0i32;
    url.chars().all(|c| {
      depth += match c {
        '(' => 1,
        ')' => -1,
        _ => 0,
      };
      depth >= 0
    }) && depth == 0
  };
  for c in url.chars() {
    match c {
      '(' if !balanced => out.push_str("%28"),
      ')' if !balanced => out.push_str("%29"),
      '<' => out.push_str("%3C"),
      '>' => out.push_str("%3E"),
      '\\' => out.push_str("%5C"),
      '|' => out.push_str("%7C"),
      c if c.is_whitespace() || c.is_control() => out.push_str("%20"),
      c => out.push(c),
    }
  }
  out
}
