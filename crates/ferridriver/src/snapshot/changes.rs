//! What changed between two views, in the lines of the views.

use std::fmt::Write as _;

/// Lines that may differ before the whole view says it better, and sooner.
const MOST_CHANGES: usize = 800;

/// What the changes may be longer than the view by, so that a small page still tells.
const LONGER: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step<'a> {
  Kept(&'a str),
  Added(&'a str),
  Removed(&'a str),
}

/// The lines of `new` that `old` has not, each under the lines it is in, and those of `old`
/// that are gone. `None` when that is longer than `new` itself.
pub(super) fn between(old: &str, new: &str) -> Option<String> {
  let (old, lines): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
  let mut text = String::new();
  // The lines the next one is in, and whether they were written.
  let mut around: Vec<(&str, bool)> = Vec::new();
  for step in steps(&old, &lines)? {
    let (Step::Kept(line) | Step::Added(line) | Step::Removed(line)) = step;
    while around.pop_if(|(outer, _)| indent(outer) >= indent(line)).is_some() {}
    let changed = !matches!(step, Step::Kept(_));
    if changed {
      for (outer, written) in &mut around {
        if !std::mem::replace(written, true) {
          let _ = writeln!(text, "{outer} …");
        }
      }
      let _ = match step {
        Step::Removed(_) => writeln!(
          text,
          "{}- removed: {}",
          " ".repeat(indent(line)),
          line.trim_start_matches(' ').trim_start_matches("- ")
        ),
        _ => writeln!(text, "{line}"),
      };
    }
    around.push((line, changed));
  }
  text.pop();
  (text.len() <= new.len() + LONGER).then_some(text)
}

fn indent(line: &str) -> usize {
  line.len() - line.trim_start_matches(' ').len()
}

/// The fewest lines to add and remove to get from `old` to `new` (Myers, "An O(ND)
/// Difference Algorithm and Its Variations"), in the order of the lines.
fn steps<'a>(old: &[&'a str], new: &[&'a str]) -> Option<Vec<Step<'a>>> {
  let same = |(one, other): &(&&str, &&str)| one == other;
  let head = old.iter().zip(new).take_while(same).count();
  let (kept, old) = old.split_at(head);
  let (_, new) = new.split_at(head);
  let tail = old.iter().rev().zip(new.iter().rev()).take_while(same).count();
  let (old, kept_after) = old.split_at(old.len() - tail);
  let (new, _) = new.split_at(new.len() - tail);

  let mut all: Vec<Step<'a>> = kept.iter().map(|line| Step::Kept(line)).collect();
  all.extend(middle(old, new)?);
  all.extend(kept_after.iter().map(|line| Step::Kept(line)));
  Some(all)
}

fn middle<'a>(old: &[&'a str], new: &[&'a str]) -> Option<Vec<Step<'a>>> {
  let most = (old.len() + new.len()).min(MOST_CHANGES);
  let at = |diagonal: isize| usize::try_from(diagonal + most.cast_signed() + 1).unwrap_or(0);
  // For each diagonal, how far into `old` so many changes get.
  let mut far = vec![0usize; 2 * most + 3];
  let mut rounds: Vec<Vec<usize>> = Vec::new();
  let down = |far: &[usize], diagonal: isize, changes: isize| {
    let (less, more) = (far.get(at(diagonal - 1)), far.get(at(diagonal + 1)));
    diagonal == -changes || (diagonal != changes && less < more)
  };
  for changes in 0..=most.cast_signed() {
    rounds.push(far.clone());
    for diagonal in (-changes..=changes).step_by(2) {
      let mut x = if down(&far, diagonal, changes) {
        *far.get(at(diagonal + 1))?
      } else {
        far.get(at(diagonal - 1))? + 1
      };
      while let Some(y) = x.checked_add_signed(-diagonal)
        && let (Some(one), Some(other)) = (old.get(x), new.get(y))
        && one == other
      {
        x += 1;
      }
      *far.get_mut(at(diagonal))? = x;
      if x >= old.len() && x.checked_add_signed(-diagonal).is_some_and(|y| y >= new.len()) {
        return back(old, new, &rounds, &down, &at);
      }
    }
  }
  None
}

/// The way back from the end, one round of changes at a time.
fn back<'a>(
  old: &[&'a str],
  new: &[&'a str],
  rounds: &[Vec<usize>],
  down: &dyn Fn(&[usize], isize, isize) -> bool,
  at: &dyn Fn(isize) -> usize,
) -> Option<Vec<Step<'a>>> {
  let (mut x, mut y) = (old.len(), new.len());
  let mut steps = Vec::with_capacity(x.max(y));
  for (changes, far) in rounds.iter().enumerate().rev() {
    let diagonal = x.cast_signed() - y.cast_signed();
    let added = down(far, diagonal, changes.cast_signed());
    let before = if added { diagonal + 1 } else { diagonal - 1 };
    let from = if changes == 0 { 0 } else { *far.get(at(before))? };
    let from_y = from.checked_add_signed(-before).unwrap_or(0);
    while x > from && y > if changes == 0 { 0 } else { from_y } {
      (x, y) = (x - 1, y - 1);
      steps.push(Step::Kept(old.get(x)?));
    }
    if changes == 0 {
      break;
    }
    if added {
      y -= 1;
      steps.push(Step::Added(new.get(y)?));
    } else {
      x -= 1;
      steps.push(Step::Removed(old.get(x)?));
    }
  }
  steps.reverse();
  Some(steps)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_change_is_shown_in_what_it_is_in() {
    let old = "- main:\n  - list:\n    - listitem: one\n    - listitem: two\n- text: end";
    let new = "- main:\n  - list:\n    - listitem: one\n    - listitem: three\n- text: end";
    assert_eq!(
      between(old, new).as_deref(),
      Some("- main: …\n  - list: …\n    - removed: listitem: two\n    - listitem: three")
    );
  }

  #[test]
  fn what_came_and_what_went_are_both_told() {
    assert_eq!(
      between("- text: a", "- text: a\n- alert: Saved").as_deref(),
      Some("- alert: Saved")
    );
    assert_eq!(
      between("- text: a\n- button \"Pay\" [ref=e1]", "- text: a").as_deref(),
      Some("- removed: button \"Pay\" [ref=e1]")
    );
  }

  #[test]
  fn another_page_is_not_told_as_changes() {
    let page = |name: &str| {
      (0..60)
        .map(|line| format!("- text: {name} {line}"))
        .collect::<Vec<_>>()
        .join("\n")
    };
    assert_eq!(between(&page("old"), &page("new")), None);
    let long = |name: &str| {
      (0..4000)
        .map(|line| format!("{name} {line}"))
        .collect::<Vec<_>>()
        .join("\n")
    };
    assert_eq!(between(&long("old"), &long("new")), None);
  }

  #[test]
  fn the_steps_lead_from_one_to_the_other() {
    let texts = [
      "a b c a b b a",
      "c b a b a c",
      "",
      "a",
      "a b c",
      "x a y b z c",
      "c c c a a a b",
    ];
    for old in texts {
      for new in texts {
        let (old, new): (Vec<&str>, Vec<&str>) = (old.split(' ').collect(), new.split(' ').collect());
        let steps = steps(&old, &new).expect("few lines");
        let of = |wanted: fn(&Step<'_>) -> bool| -> Vec<&str> {
          let chosen = steps.iter().filter(|step| wanted(step));
          chosen
            .map(|step| match step {
              Step::Kept(line) | Step::Added(line) | Step::Removed(line) => *line,
            })
            .collect()
        };
        assert_eq!(of(|step| !matches!(step, Step::Added(_))), old);
        assert_eq!(of(|step| !matches!(step, Step::Removed(_))), new);
      }
    }
    let few = steps(&["a", "b", "c", "a", "b", "b", "a"], &["c", "b", "a", "b", "a", "c"]).expect("few lines");
    assert_eq!(few.iter().filter(|step| !matches!(step, Step::Kept(_))).count(), 5);
  }
}
