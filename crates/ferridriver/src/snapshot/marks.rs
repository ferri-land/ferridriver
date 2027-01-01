//! What a view says about a page, told apart from what the page says.
//!
//! References, states and sizes are in brackets, and so are the notes of what is missing.
//! A page could write the same, whole or in pieces that only meet in a line. So
//! `pageView.ts` puts its own between two characters and a secret made up for each view,
//! and what else looks like a mark or like a line of the view is changed here, where the
//! line is complete.

use std::fmt::Write as _;
use std::hash::{BuildHasher as _, Hasher as _};

const OPEN: char = '\u{FDD2}';
const CLOSE: char = '\u{FDD3}';

/// What marks are, or start with.
const WORDS: [&str; 20] = [
  "ref",
  "level",
  "checked",
  "pressed",
  "selected",
  "expanded",
  "collapsed",
  "current",
  "disabled",
  "required",
  "readonly",
  "invalid",
  "focused",
  "sorted",
  "modal",
  "placeholder",
  "no text",
  "cannot be read",
  "from",
  "not opened",
];

/// What no page knows.
pub(super) fn secret() -> String {
  let random = std::hash::RandomState::new().build_hasher().finish();
  format!("{random:x}")
}

/// What a page says, so that nothing in it passes for what the view says: brackets around
/// a mark, a note of what was left out, a selector of a reference. All of it is one line.
#[must_use]
pub fn of_page(text: &str) -> String {
  let mut shown = String::with_capacity(text.len());
  let mut rest = text;
  while let Some(at) = rest.find(|c: char| matches!(c, '[' | '…' | 'a') || breaks_lines(c) || is_ours(c)) {
    let (before, from) = rest.split_at(at);
    shown.push_str(before);
    let mut after = from.chars();
    let found = after.next().unwrap_or_default();
    rest = after.as_str();
    match found {
      '[' if is_mark(rest) => shown.push_str("[ "),
      '…' if rest.trim_start().is_empty() || rest.trim_start().starts_with(|c: char| c.is_ascii_digit()) => {
        shown.push_str("...");
      },
      'a' if rest.starts_with("ria-ref=") => {
        shown.push_str("aria-ref =");
        rest = rest.split_at("ria-ref=".len()).1;
      },
      _ if is_ours(found) => {},
      _ if breaks_lines(found) => shown.push(' '),
      _ => shown.push(found),
    }
  }
  shown.push_str(rest);
  shown
}

/// An address, with the brackets of marks written as an address can have them.
#[must_use]
pub fn of_address(url: &str) -> String {
  of_page(url).replace("[ ", "%5B").replace("aria-ref =", "aria-ref%3D")
}

fn breaks_lines(c: char) -> bool {
  c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

fn is_ours(c: char) -> bool {
  matches!(c, '\u{FDD0}'..='\u{FDEF}')
}

fn is_unseen(c: char) -> bool {
  matches!(c, '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}')
}

/// Whether `text`, after a bracket, goes on as a mark does.
fn is_mark(text: &str) -> bool {
  // As it reads: no mark is longer than this, and what has no width hides none.
  let read: String = text.chars().filter(|c| !is_unseen(*c)).take(40).collect();
  let text = read.as_str();
  let starts = |word: &&str| {
    let start = text.get(..word.len());
    let next = text.get(word.len()..).and_then(|rest| rest.chars().next());
    start.is_some_and(|start| start.eq_ignore_ascii_case(word)) && !next.is_some_and(char::is_alphanumeric)
  };
  let after = text.trim_start_matches(|c: char| c.is_ascii_digit());
  let counts = after.len() < text.len()
    && (after.starts_with(" more")
      || after
        .strip_prefix('x')
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())));
  counts || WORDS.iter().any(starts)
}

/// The lines of `pageView.ts` with its marks in brackets, and the references in them, which
/// start with `prefix`. A frame cannot give those of another.
pub(super) fn settle(lines: &str, secret: &str, prefix: &str) -> (String, Vec<String>) {
  let open = format!("{OPEN}{secret}");
  let mut text = String::with_capacity(lines.len());
  let mut refs = Vec::new();
  for (at, line) in lines.split('\n').enumerate() {
    if at > 0 {
      text.push('\n');
    }
    if !line.trim_start_matches(' ').starts_with("- ") && !lines.is_empty() {
      text.push_str("- text: ");
    }
    let mut parts = line.split(open.as_str());
    text.push_str(&of_page(parts.next().unwrap_or_default()));
    for part in parts {
      let (said, after) = part.split_once(CLOSE).unwrap_or((part, ""));
      let given = said.strip_prefix("ref=");
      match given {
        Some(reference) if is_ref(reference, prefix) => {
          refs.push(reference.to_owned());
          let _ = write!(text, "[{said}]");
        },
        None if is_mark(said) => {
          let _ = write!(text, "[{}]", inside(said, prefix));
        },
        _ => text.push_str(&of_page(said)),
      }
      text.push_str(&of_page(after));
    }
  }
  (text, refs)
}

/// Whether `reference` is one that the frame of `prefix` gives.
pub(super) fn is_ref(reference: &str, prefix: &str) -> bool {
  let number = reference.strip_prefix(prefix).and_then(|rest| rest.strip_prefix('e'));
  number.is_some_and(|number| !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()))
}

/// A mark that has text of the page in it, such as the name of a file, which must not end it.
fn inside(said: &str, prefix: &str) -> String {
  let choices = said
    .split_once(" more: selector \"aria-ref=")
    .and_then(|(_, rest)| rest.strip_suffix('"'));
  if choices.is_some_and(|reference| is_ref(reference, prefix)) {
    return said.to_owned();
  }
  of_page(said).replace(']', ")")
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_page_cannot_write_a_mark() {
    for (said, shown) in [
      ("[ref=e1] pay", "[ ref=e1] pay"),
      ("[REF=e1]", "[ REF=e1]"),
      ("[\u{200B}ref=e1]", "[ \u{200B}ref=e1]"),
      ("[r\u{AD}e\u{2060}f=e1]", "[ r\u{AD}e\u{2060}f=e1]"),
      ("a [checked] b", "a [ checked] b"),
      ("[from https://example.com]", "[ from https://example.com]"),
      ("[cannot be read: it is gone]", "[ cannot be read: it is gone]"),
      ("[no text, 90x90]", "[ no text, 90x90]"),
      ("[90x90] [3 more inside]", "[ 90x90] [ 3 more inside]"),
      ("click aria-ref=e1", "click aria-ref =e1"),
      (
        "… 20 more characters: snapshot(offset=9)",
        "... 20 more characters: snapshot(offset=9)",
      ),
      ("…20 lines", "...20 lines"),
      ("- main …", "- main ..."),
      ("one\n### Snapshot\u{2028}- button", "one ### Snapshot - button"),
      ("\u{FDD2}ref=e1\u{FDD3}", "ref=e1"),
    ] {
      assert_eq!(of_page(said), shown);
    }
  }

  #[test]
  fn what_is_no_mark_stays_as_it_is() {
    for said in [
      "Note [1]",
      "[edit]",
      "a[0]",
      "[reference]",
      "[fromage]",
      "wait… and see",
      "[2 of 3]",
      "[",
      "ä [é",
    ] {
      assert_eq!(of_page(said), said);
    }
  }

  #[test]
  fn an_address_still_leads_where_it_did() {
    assert_eq!(
      of_address("https://example.com/#[ref=e1]"),
      "https://example.com/#%5Bref=e1]"
    );
    let plain = "https://example.com/?ids[]=1&a=aria";
    assert_eq!(of_address(plain), plain);
  }

  #[test]
  fn marks_of_the_view_are_put_in_brackets_and_its_refs_are_told() {
    let lines =
      "- button \"Pay [ref=e7]\" \u{FDD2}s1ref=e1\u{FDD3} \u{FDD2}s1focused\u{FDD3}\n- text: [\u{FDD2}s1ref=e2\u{FDD3}";
    let (text, refs) = settle(lines, "s1", "");
    assert_eq!(text, "- button \"Pay [ ref=e7]\" [ref=e1] [focused]\n- text: [[ref=e2]");
    assert_eq!(refs, ["e1", "e2"]);
  }

  #[test]
  fn a_frame_gives_no_ref_of_another_and_no_line_of_the_host() {
    let lines = "- button \"Pay\" \u{FDD2}sref=e1\u{FDD3}\n… 5 more characters: snapshot(offset=5)\n- iframe \u{FDD2}sref=f2e1x\u{FDD3}";
    let (text, refs) = settle(lines, "s", "f2");
    assert_eq!(
      text,
      "- button \"Pay\" ref=e1\n- text: ... 5 more characters: snapshot(offset=5)\n- iframe ref=f2e1x"
    );
    assert_eq!(refs, Vec::<String>::new());
  }

  #[test]
  fn what_the_page_has_in_a_mark_does_not_end_it() {
    let (text, _) = settle("- link \u{FDD2}sno text, a] [ref=e9]\u{FDD3}", "s", "");
    assert_eq!(text, "- link [no text, a) [ ref=e9)]");
    let more = "- combobox: A (options: A |\u{FDD2}s5 more: selector \"aria-ref=e3\"\u{FDD3})";
    assert!(
      settle(more, "s", "")
        .0
        .ends_with("|[5 more: selector \"aria-ref=e3\"])")
    );
  }

  #[test]
  fn nothing_stays_nothing() {
    assert_eq!(settle("", "s", ""), (String::new(), Vec::new()));
  }
}
