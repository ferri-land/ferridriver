//! A view cut to a number of characters, with what is missing and how to get it.

use std::fmt::Write as _;

/// How many of a run of like lines stay when the rest is folded away, the most that fit.
const KEPT: [usize; 4] = [50, 20, 10, 5];

/// A line that is shown, and how many characters of the view come before it.
struct Shown<'a> {
  text: std::borrow::Cow<'a, str>,
  before: usize,
}

/// A line of the view and the lines under it.
struct Node<'a> {
  line: &'a str,
  indent: usize,
  before: usize,
  /// Up to where the lines under it go.
  end: usize,
  inside: Vec<Node<'a>>,
}

/// `text` from character `offset` on, in `most` characters. `call` words the call that gets
/// the view from an offset on, in so many characters.
///
/// Long lists and tables are folded first, so that what comes after them is seen too.
pub(super) fn cut(
  text: &str,
  offset: usize,
  most: usize,
  call: &dyn Fn(Option<usize>, Option<usize>) -> String,
) -> String {
  let total = text.chars().count();
  if offset > 0 && offset >= total {
    return format!("(nothing from character {offset} on: the view has {total})");
  }
  if total - offset <= most {
    return skip(text, offset).to_owned();
  }
  if offset > 0 {
    return tail(&lines(skip(text, offset), offset), total, most, call);
  }
  let tree = tree(text);
  let mut folded = Vec::new();
  for kept in KEPT {
    folded.clear();
    fold(&tree, kept, most, call, &mut folded);
    if length(&folded) <= most {
      return join(&folded);
    }
  }
  tail(&folded, total, most, call)
}

fn skip(text: &str, chars: usize) -> &str {
  text.char_indices().nth(chars).map_or("", |(at, _)| text.split_at(at).1)
}

fn lines(text: &str, mut before: usize) -> Vec<Shown<'_>> {
  text
    .lines()
    .map(|line| {
      let shown = Shown {
        text: line.into(),
        before,
      };
      before += line.chars().count() + 1;
      shown
    })
    .collect()
}

fn length(shown: &[Shown<'_>]) -> usize {
  shown.iter().map(|line| line.text.chars().count() + 1).sum()
}

fn join(shown: &[Shown<'_>]) -> String {
  let lines: Vec<&str> = shown.iter().map(|line| line.text.as_ref()).collect();
  lines.join("\n")
}

/// As many whole lines as fit, then how much of `total` is missing.
fn tail(
  shown: &[Shown<'_>],
  total: usize,
  most: usize,
  call: &dyn Fn(Option<usize>, Option<usize>) -> String,
) -> String {
  let mut left = most;
  let mut text = String::new();
  let mut next = total;
  for (at, line) in shown.iter().enumerate() {
    let chars = line.text.chars().count() + 1;
    if chars > left {
      next = line.before;
      // A line that fits nowhere is cut itself.
      if at == 0 {
        text.extend(line.text.chars().take(most));
        text.push('\n');
        next += most;
      }
      break;
    }
    left -= chars;
    text.push_str(&line.text);
    text.push('\n');
  }
  let _ = write!(text, "… {} more characters: {}", total - next, call(Some(next), None));
  text
}

fn tree(text: &str) -> Vec<Node<'_>> {
  let mut open: Vec<Node<'_>> = Vec::new();
  let mut top = Vec::new();
  let mut before = 0;
  for line in text.lines() {
    let indent = line.len() - line.trim_start_matches(' ').len();
    close(&mut open, &mut top, indent, before);
    open.push(Node {
      line,
      indent,
      before,
      end: 0,
      inside: Vec::new(),
    });
    before += line.chars().count() + 1;
  }
  close(&mut open, &mut top, 0, before.saturating_sub(1));
  top
}

/// Put the nodes that end before a line of `indent` into the ones they are in.
fn close<'a>(open: &mut Vec<Node<'a>>, top: &mut Vec<Node<'a>>, indent: usize, end: usize) {
  while let Some(mut node) = open.pop_if(|node| node.indent >= indent) {
    node.end = end;
    match open.last_mut() {
      Some(parent) => parent.inside.push(node),
      None => top.push(node),
    }
  }
}

/// What a line shows: `row` of `- row: A | B`.
fn kind(line: &str) -> &str {
  let rest = line.trim_start_matches(' ').trim_start_matches("- ");
  rest.split([' ', ':']).next().unwrap_or_default()
}

fn fold<'a>(
  nodes: &[Node<'a>],
  kept: usize,
  most: usize,
  call: &dyn Fn(Option<usize>, Option<usize>) -> String,
  shown: &mut Vec<Shown<'a>>,
) {
  for run in nodes.chunk_by(|one, next| kind(one.line) == kind(next.line)) {
    // Folding one or two away would say no less.
    let (stay, away) = if run.len() > kept + 2 {
      run.split_at(kept)
    } else {
      (run, &[][..])
    };
    for node in stay {
      shown.push(Shown {
        text: node.line.into(),
        before: node.before,
      });
      fold(&node.inside, kept, most, call, shown);
    }
    if let (Some(first), Some(last)) = (away.first(), away.last()) {
      let missing = last.end - first.before;
      let notice = format!(
        "{}… {} more like these, {missing} characters: {}",
        " ".repeat(first.indent),
        away.len(),
        call(Some(first.before), Some(missing.min(most))),
      );
      shown.push(Shown {
        text: notice.into(),
        before: first.before,
      });
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn call(offset: Option<usize>, most: Option<usize>) -> String {
    format!("get({offset:?}, {most:?})")
  }

  fn table(rows: usize) -> String {
    let rows: Vec<String> = (0..rows).map(|row| format!("  - row: {row:03} | Paid")).collect();
    format!("- table:\n{}\n- text: Total 42", rows.join("\n"))
  }

  #[test]
  fn a_view_that_fits_is_whole() {
    let text = table(3);
    assert_eq!(cut(&text, 0, text.len(), &call), text);
  }

  #[test]
  fn a_long_table_is_folded_and_what_follows_it_stays() {
    let text = table(100);
    let view = cut(&text, 0, 800, &call);
    assert!(
      view.contains("- row: 019 | Paid\n  … 80 more like these, 1600 characters: get(Some(409), Some(800))\n"),
      "{view}"
    );
    assert!(view.ends_with("- text: Total 42"), "{view}");
  }

  #[test]
  fn the_call_of_a_fold_gets_the_lines_it_folded() {
    let text = table(100);
    let view = cut(&text, 409, 1600, &call);
    assert!(view.starts_with("  - row: 020 | Paid\n"), "{view}");
    assert!(view.contains("- row: 099 | Paid\n… 16 more characters"), "{view}");
  }

  #[test]
  fn the_end_is_cut_at_a_line_and_goes_on_from_there() {
    let text = "- text: one\n- heading \"two\"\n- text: three";
    let view = cut(text, 0, 30, &call);
    assert_eq!(
      view,
      "- text: one\n- heading \"two\"\n… 13 more characters: get(Some(28), None)"
    );
    assert_eq!(cut(text, 28, 30, &call), "- text: three");
  }

  #[test]
  fn a_line_longer_than_the_budget_is_cut_in_it_and_none_of_it_is_lost() {
    let text = format!("- text: {}", "ä".repeat(100));
    let view = cut(&text, 0, 50, &call);
    assert_eq!(
      view,
      format!("- text: {}\n… 58 more characters: get(Some(50), None)", "ä".repeat(42))
    );
    assert_eq!(cut(&text, 50, 100, &call), "ä".repeat(58));
  }

  #[test]
  fn an_offset_past_the_end_says_so() {
    assert_eq!(
      cut("- text: a", 20, 50, &call),
      "(nothing from character 20 on: the view has 9)"
    );
  }
}
