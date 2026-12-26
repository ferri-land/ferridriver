//! Which scenarios run: by their tags, by where they are, by their names.

use std::path::Path;

use ferridriver_test::tags::TagExpression;

use crate::scenario::ScenarioExecution;

/// The tags a file has by where it is: `@game` for all in a directory of that
/// name or called `@game.feature`, as `playwright-bdd` reads them.
#[must_use]
pub fn tags_from_path(path: &Path) -> Vec<String> {
  // What the suite itself is in says nothing about it.
  let root = std::env::current_dir().unwrap_or_default();
  let path = path.strip_prefix(&root).unwrap_or(path);
  let parts: Vec<&str> = path.iter().filter_map(|part| part.to_str()).collect();
  if parts.contains(&"node_modules") {
    return Vec::new();
  }
  let last = parts.len().saturating_sub(1);
  let tags = parts.iter().enumerate().flat_map(|(at, part)| {
    let part = if at == last {
      part.split('.').next().unwrap_or(part)
    } else {
      part
    };
    let marked = part.split_inclusive(|c: char| c == '@' || c.is_whitespace());
    let mut tags = Vec::new();
    let mut opened = false;
    for piece in marked {
      let name = piece.trim_end_matches(|c: char| c == '@' || c.is_whitespace());
      if opened && !name.is_empty() {
        tags.push(format!("@{name}"));
      }
      opened = piece.ends_with('@');
    }
    tags
  });
  tags.collect()
}

/// The scenarios `expression` is for that also have `tags`.
pub(crate) fn also_tagged(expression: Option<TagExpression>, tags: Vec<String>) -> Option<TagExpression> {
  tags
    .into_iter()
    .map(TagExpression::Tag)
    .fold(expression, |all, tag| match all {
      Some(all) => Some(TagExpression::And(Box::new(all), Box::new(tag))),
      None => Some(tag),
    })
}

// ── Scenario filtering ──

/// Filter scenarios by tag expression.
pub fn filter_scenarios(scenarios: &mut Vec<ScenarioExecution>, expr: &TagExpression) {
  scenarios.retain(|s| expr.matches(&s.tags));
}

/// Filter scenarios by grep pattern (scenario name match).
pub fn filter_by_grep(scenarios: &mut Vec<ScenarioExecution>, pattern: &str, invert: bool) {
  // Case-insensitive regex. If pattern is invalid regex, fall back to
  // case-insensitive substring match (user typed plain text, not regex).
  let re = regex::RegexBuilder::new(pattern).case_insensitive(true).build().ok();
  let pattern_lower = pattern.to_lowercase();

  scenarios.retain(|s| {
    let matches = if let Some(ref r) = re {
      r.is_match(&s.name)
    } else {
      s.name.to_lowercase().contains(&pattern_lower)
    };
    if invert { !matches } else { matches }
  });
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_path_has_the_tags_in_it() {
    let tags = |path: &str| tags_from_path(Path::new(path)).join(" ");
    assert_eq!(tags("features/@game/@slow/play.feature"), "@game @slow");
    assert_eq!(tags("features/@video-player.mobile.feature"), "@video-player");
    assert_eq!(tags("features/shop @a @b/x.feature"), "@a @b");
    assert_eq!(tags("features/me@home/x.feature"), "@home");
    assert_eq!(tags("node_modules/@acme/steps.js"), "");
    let own = std::env::current_dir().unwrap().join("steps/@game/a.ts");
    assert_eq!(tags_from_path(&own), ["@game"]);
  }
}
