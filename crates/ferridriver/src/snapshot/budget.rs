//! A view cut to a number of characters, with what is missing and how to get it.

use rustc_hash::FxHashMap;

/// Lines at the end of a folded run that stay, as long as they take no more than a tenth
/// of the room.
const ENDS: usize = 3;

/// A part of the view that is shown, or the note that stands for a part that is not.
#[derive(Clone)]
struct Shown<'a> {
  text: std::borrow::Cow<'a, str>,
  /// Characters of the view that come before it.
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

/// Words the call that gets the view from a character on, up to another if it is not the end.
type Call<'a> = &'a dyn Fn(usize, Option<usize>) -> String;

/// How much of each run of like lines is shown.
struct Plan<'a> {
  /// Of a run that `more` does not name.
  kept: usize,
  /// By the character a run starts at.
  more: FxHashMap<usize, usize>,
  /// A run, and the characters there are for a part of what comes next in it.
  part: Option<(usize, usize)>,
  /// The characters the end of a run may take.
  end: usize,
  call: Call<'a>,
}

/// A run that is not shown whole.
struct Fold {
  /// The character it starts at.
  run: usize,
  kept: usize,
  of: usize,
}

/// Characters `from` to `to` of `text`, in about `most` characters.
///
/// A view that starts at the top has long runs of like lines folded, each no further than it
/// takes, so that what comes after them is seen too. A later part is read on from where the
/// last one ended. The calls that a view names get what it leaves out, each part once.
pub(super) fn cut(text: &str, from: usize, to: Option<usize>, most: usize, call: Call<'_>) -> String {
  let total = text.chars().count();
  let to = to.filter(|to| *to < total);
  if from > 0 && from >= to.unwrap_or(total) {
    return format!("(nothing from character {from} on: the view has {total})");
  }
  let part = skip(text, from);
  let part = to.map_or(part, |to| {
    let part = first(part, to - from);
    part.strip_suffix('\n').unwrap_or(part)
  });
  if part.chars().count() <= most {
    return part.to_owned();
  }
  if from > 0 || to.is_some() {
    return read_on(&lines(part, from), (total, to), most, call);
  }
  folded(&tree(text), total, most, call)
}

/// The tree with its runs folded as far as it takes to fit, and not further.
fn folded(tree: &[Node<'_>], total: usize, most: usize, call: Call<'_>) -> String {
  let mut plan = Plan {
    kept: 1,
    more: FxHashMap::default(),
    part: None,
    end: most / 10,
    call,
  };
  let fits = |plan: &Plan<'_>| length(&show(tree, plan).0) <= most;
  if !fits(&plan) {
    let (as_it_comes, _) = show(tree, &plan);
    // Not even one of each fits, so the longest are left to their notes, unless those would
    // take the room that the page has more use for.
    plan.kept = 0;
    if length(&show(tree, &plan).0) > most / 2 {
      return read_on(&as_it_comes, (total, None), most, call);
    }
  }
  plan.kept = the_most(plan.kept, longest_run(tree), |kept| {
    fits(&Plan {
      kept,
      more: FxHashMap::default(),
      part: None,
      ..plan
    })
  });
  let (_, folds) = show(tree, &plan);
  for fold in &folds {
    if most - length(&show(tree, &plan).0) <= most / 20 {
      break;
    }
    let kept = the_most(fold.kept, fold.of, |kept| {
      let more = plan
        .more
        .iter()
        .map(|(run, kept)| (*run, *kept))
        .chain([(fold.run, kept)]);
      fits(&Plan {
        more: more.collect(),
        part: None,
        ..plan
      })
    });
    plan.more.insert(fold.run, kept);
  }
  let (shown, folds) = show(tree, &plan);
  let left = most - length(&shown);
  // A note of its own takes as much room as the one it stands in for.
  if left > (most / 10).max(20)
    && let Some(fold) = folds.first()
  {
    // The character the note names has more digits then.
    plan.part = Some((fold.run, left - 10));
  }
  join(&show(tree, &plan).0)
}

/// The greatest number from `least` to `most` that `fits`, which `least` does.
fn the_most(least: usize, most: usize, fits: impl Fn(usize) -> bool) -> usize {
  let (mut least, mut above) = (least, most + 1);
  while above - least > 1 {
    let middle = least.midpoint(above);
    if fits(middle) {
      least = middle;
    } else {
      above = middle;
    }
  }
  least
}

/// Lines as they come until `most` characters are full, then how much is missing of a view
/// of `total`, or of its part up to `to`.
fn read_on(shown: &[Shown<'_>], (total, to): (usize, Option<usize>), most: usize, call: Call<'_>) -> String {
  let (kept, next) = fill(shown, most, most / 10);
  let Some(next) = next else {
    return join(&kept);
  };
  let missing = to.unwrap_or(total) - next;
  format!("{}\n… {missing} more characters: {}", join(&kept), call(next, to))
}

/// As many of `shown` as `room` has, and a part of the next one where more than `spare` is
/// left, with the character of the view it ends at.
fn fill<'a>(shown: &[Shown<'a>], room: usize, spare: usize) -> (Vec<Shown<'a>>, Option<usize>) {
  let mut left = room;
  let mut kept = Vec::new();
  for line in shown {
    let chars = line.text.chars().count() + 1;
    if chars <= left {
      left -= chars;
      kept.push(line.clone());
      continue;
    }
    // A note is not a part of the view to be read on in.
    let note = line.text.trim_start_matches(' ').starts_with('…');
    if note || (left <= spare && !kept.is_empty()) {
      return (kept, Some(line.before));
    }
    let part = first(&line.text, break_in(&line.text, left));
    kept.push(Shown {
      text: part.to_owned().into(),
      before: line.before,
    });
    return (kept, Some(line.before + part.chars().count()));
  }
  (kept, None)
}

/// Where a line is cut that has no room: after a word, and never in a mark such as
/// `[ref=e12]`, whose first half is another.
fn break_in(line: &str, room: usize) -> usize {
  let part = first(line, room);
  let count = |upto: usize| part.split_at(upto).0.chars().count();
  if let Some(space) = part.rfind(' ').map(|at| count(at) + 1)
    && space > room - room / 4
  {
    return space;
  }
  match part.rfind('[') {
    Some(open) if open > 0 && !part.split_at(open).1.contains(']') => count(open),
    _ => room,
  }
}

fn skip(text: &str, chars: usize) -> &str {
  text.char_indices().nth(chars).map_or("", |(at, _)| text.split_at(at).1)
}

fn first(text: &str, chars: usize) -> &str {
  text
    .char_indices()
    .nth(chars)
    .map_or(text, |(at, _)| text.split_at(at).0)
}

fn lines(text: &str, mut before: usize) -> Vec<Shown<'_>> {
  text
    .split('\n')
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

fn tree(text: &str) -> Vec<Node<'_>> {
  let mut open: Vec<Node<'_>> = Vec::new();
  let mut top = Vec::new();
  let mut before = 0;
  for line in text.split('\n') {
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

fn runs<'t, 'a>(nodes: &'t [Node<'a>]) -> impl Iterator<Item = &'t [Node<'a>]> {
  nodes.chunk_by(|one, next| kind(one.line) == kind(next.line))
}

fn longest_run(nodes: &[Node<'_>]) -> usize {
  let inside = nodes.iter().map(|node| longest_run(&node.inside)).max();
  runs(nodes).map(<[_]>::len).max().max(inside).unwrap_or(0)
}

fn show<'a>(nodes: &[Node<'a>], plan: &Plan<'_>) -> (Vec<Shown<'a>>, Vec<Fold>) {
  let (mut shown, mut folds) = (Vec::new(), Vec::new());
  fold(nodes, plan, &mut shown, &mut folds);
  (shown, folds)
}

fn whole<'a>(node: &Node<'a>, shown: &mut Vec<Shown<'a>>) {
  shown.push(Shown {
    text: node.line.into(),
    before: node.before,
  });
  for inner in &node.inside {
    whole(inner, shown);
  }
}

fn fold<'a>(nodes: &[Node<'a>], plan: &Plan<'_>, shown: &mut Vec<Shown<'a>>, folds: &mut Vec<Fold>) {
  let with_inside = |nodes: &[Node<'a>], shown: &mut Vec<Shown<'a>>, folds: &mut Vec<Fold>| {
    for node in nodes {
      shown.push(Shown {
        text: node.line.into(),
        before: node.before,
      });
      fold(&node.inside, plan, shown, folds);
    }
  };
  for run in runs(nodes) {
    let Some((head, last)) = run.first().zip(run.last()) else {
      continue;
    };
    // What has lines in it is folded in there first.
    let at_least = usize::from(!head.inside.is_empty());
    let kept = plan.more.get(&head.before).copied().unwrap_or(plan.kept);
    let kept = kept.clamp(at_least, run.len());
    let (start, rest) = run.split_at(kept);
    let ends = rest.iter().rev().take(ENDS);
    let ends = ends.take_while(|node| last.end - node.before <= plan.end).count();
    let (away, end) = rest.split_at(rest.len() - ends);
    with_inside(start, shown, folds);
    // A note in the place of one or two would say no less.
    let Some(next) = away.first().filter(|_| away.len() > 2 || size(away) > plan.end) else {
      with_inside(rest, shown, folds);
      continue;
    };
    folds.push(Fold {
      run: head.before,
      kept,
      of: run.len(),
    });
    let mut from = next.before;
    if let Some((_, room)) = plan.part.filter(|(run, _)| *run == head.before) {
      let mut following = Vec::new();
      whole(next, &mut following);
      let (part, upto) = fill(&following, room, 0);
      if let Some(upto) = upto {
        shown.extend(part);
        from = upto;
      }
    }
    let upto = end.first().map_or(last.end, |node| node.before);
    let missing = upto - from;
    // Running text is read in order, and one paragraph is not like another.
    let what = if kind(head.line) == "text" || from > next.before {
      format!("{missing} more characters")
    } else {
      format!("{} more like these, {missing} characters", away.len())
    };
    shown.push(Shown {
      text: format!("{}… {what}: {}", " ".repeat(head.indent), (plan.call)(from, Some(upto))).into(),
      before: from,
    });
    with_inside(end, shown, folds);
  }
}

/// The characters of `nodes`, which follow each other.
fn size(nodes: &[Node<'_>]) -> usize {
  nodes
    .first()
    .zip(nodes.last())
    .map_or(0, |(first, last)| last.end - first.before)
}

#[cfg(test)]
mod tests {
  use super::*;

  const BUDGETS: [usize; 6] = [500, 1000, 2000, 5000, 9000, 20_000];

  fn call(from: usize, to: Option<usize>) -> String {
    to.map_or_else(|| format!("get({from})"), |to| format!("get({from}, {to})"))
  }

  fn table(rows: usize) -> String {
    let rows: Vec<String> = (0..rows).map(|row| format!("  - row: {row:03} | Paid")).collect();
    format!("- table:\n{}\n- text: Total 42", rows.join("\n"))
  }

  /// What the page shows, then what has to be seen after it.
  fn pages() -> Vec<(&'static str, String, &'static str)> {
    let many = |count: usize, line: &dyn Fn(usize) -> String| (0..count).map(line).collect::<Vec<_>>().join("\n");
    let clause = |number: usize| {
      format!(
        "- text: Clause {number}. {}",
        "The seller sends the goods. ".repeat(number % 9 + 1)
      )
    };
    vec![
      (
        "table",
        format!(
          "- heading \"Orders\"\n- table:\n{}\n- text: Sum 42",
          many(900, &|n| format!(
            "  - row: #{n} | Paid | {n}.50 EUR | button \"Edit\" [ref=e{n}]"
          ))
        ),
        "- text: Sum 42",
      ),
      (
        "list",
        format!(
          "- list:\n{}\n- button \"Next\" [ref=e1]",
          many(700, &|n| format!("  - listitem: Mug number {n}"))
        ),
        "- button \"Next\" [ref=e1]",
      ),
      (
        "short",
        format!(
          "- heading \"Terms\"\n{}\n- text: Returns are free for 30 days.\n- button \"Accept\" [ref=e1]",
          many(900, &|n| format!("- text: Clause {n} of the terms."))
        ),
        "- text: Returns are free for 30 days.\n- button \"Accept\" [ref=e1]",
      ),
      (
        "prose",
        format!(
          "- heading \"Terms\"\n{}\n- text: Returns are free.\n- button \"Accept\" [ref=e1]",
          many(300, &clause)
        ),
        "- text: Returns are free.\n- button \"Accept\" [ref=e1]",
      ),
      (
        "huge",
        format!(
          "- text: {}\n- text: {}\n- text: {}\n- text: {}\n- text: Bye",
          "one ".repeat(9000),
          "two ".repeat(9000),
          "three ".repeat(9000),
          "four ".repeat(9000)
        ),
        "- text: Bye",
      ),
      (
        "nested",
        many(60, &|n| {
          format!(
            "- article:\n  - heading \"Order {n}\"\n  - list:\n{}",
            many(40, &|m| format!("    - listitem: Item {m} of {n}"))
          )
        }) + "\n- text: Bye",
        "- text: Bye",
      ),
    ]
  }

  /// The parts of `text` that `view` shows and, in the place of each note, those its call gets.
  fn follow(text: &str, view: &str, most: usize, all: &mut Vec<String>, calls: &mut usize) {
    for line in view.split('\n') {
      let Some((_, asked)) = line
        .trim_start()
        .starts_with('…')
        .then(|| line.split_once("get("))
        .flatten()
      else {
        all.push(line.to_owned());
        continue;
      };
      *calls += 1;
      assert!(*calls < 2000);
      let mut numbers = asked
        .trim_end_matches(')')
        .split(", ")
        .map(|number| number.parse::<usize>().unwrap());
      let (from, to) = (numbers.next().unwrap(), numbers.next());
      // A part that ends in a line goes on in the same one.
      let inside = text.chars().nth(from - 1) != Some('\n');
      let mut rest = Vec::new();
      follow(text, &cut(text, from, to, most, &call), most, &mut rest, calls);
      let mut rest = rest.into_iter();
      if inside && let (Some(line), Some(more)) = (all.last_mut(), rest.next()) {
        line.push_str(&more);
      }
      all.extend(rest);
    }
  }

  #[test]
  fn a_view_over_its_budget_uses_it_and_shows_what_follows() {
    for (name, text, after) in pages() {
      for most in BUDGETS {
        let view = cut(&text, 0, None, most, &call);
        let used = view.chars().count();
        assert!(
          used >= text.chars().count().min(most * 4 / 5),
          "{name} uses {used} of {most}"
        );
        assert!(used <= most, "{name} uses {used} of {most}");
        assert!(
          view.ends_with(after),
          "{name} in {most} ends with {}",
          skip(&view, used.saturating_sub(200))
        );
      }
    }
  }

  #[test]
  fn the_calls_of_a_view_get_the_rest_of_it_once() {
    for (name, text, _) in pages() {
      for most in BUDGETS {
        let mut all = Vec::new();
        follow(&text, &cut(&text, 0, None, most, &call), most, &mut all, &mut 0);
        assert!(all.join("\n") == text, "{name} in {most}");
      }
    }
  }

  #[test]
  fn a_view_that_fits_is_whole() {
    let text = table(3);
    assert_eq!(cut(&text, 0, None, text.len(), &call), text);
  }

  #[test]
  fn a_long_table_is_folded_and_what_follows_it_stays() {
    let view = cut(&table(100), 0, None, 800, &call);
    assert!(view.contains("more like these, "), "{view}");
    assert!(
      view.ends_with("  - row: 097 | Paid\n  - row: 098 | Paid\n  - row: 099 | Paid\n- text: Total 42"),
      "{view}"
    );
  }

  #[test]
  fn paragraphs_are_not_like_each_other() {
    let text = (0..200)
      .map(|n| format!("- text: Clause {n}"))
      .collect::<Vec<_>>()
      .join("\n");
    let view = cut(&text, 0, None, 1000, &call);
    assert!(view.contains(" more characters: get("), "{view}");
    assert!(!view.contains("like these"), "{view}");
  }

  #[test]
  fn the_call_of_a_fold_gets_what_it_folded_and_no_more() {
    let text = table(100);
    assert_eq!(
      cut(&text, 409, Some(449), 800, &call),
      "  - row: 020 | Paid\n  - row: 021 | Paid"
    );
    assert!(cut(&text, 409, Some(2009), 800, &call).ends_with(" more characters: get(1209, 2009)"));
  }

  #[test]
  fn the_end_is_cut_at_a_line_and_goes_on_from_there() {
    let text = "- text: one\n- heading \"two\"\n- text: three";
    let view = cut(text, 0, None, 30, &call);
    assert_eq!(view, "- text: one\n- heading \"two\"\n… 13 more characters: get(28)");
    assert_eq!(cut(text, 28, None, 30, &call), "- text: three");
  }

  #[test]
  fn a_line_longer_than_the_budget_is_cut_in_it_and_none_of_it_is_lost() {
    let text = format!("- text: {}", "ä".repeat(100));
    let view = cut(&text, 0, None, 50, &call);
    assert_eq!(
      view,
      format!("- text: {}\n… 58 more characters: get(50)", "ä".repeat(42))
    );
    assert_eq!(cut(&text, 50, None, 100, &call), "ä".repeat(58));
  }

  #[test]
  fn a_line_is_not_cut_in_a_mark() {
    let text = "- button \"Pay\" [ref=e1234] [focused]";
    assert!(cut(text, 0, None, 22, &call).starts_with("- button \"Pay\" \n… "));
  }

  #[test]
  fn an_offset_past_the_end_says_so() {
    assert_eq!(
      cut("- text: a", 20, None, 50, &call),
      "(nothing from character 20 on: the view has 9)"
    );
  }
}
