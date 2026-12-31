//! What a site asks of robots, in the way of RFC 9309.

use std::time::Duration;

/// The name a site can address in its robots.txt.
const AGENT: &str = "ferridriver";

/// A rule that names more of the path wins, and one that allows wins a tie.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
  allows: bool,
  path: String,
}

/// The rules of one host that apply here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Robots {
  rules: Vec<Rule>,
  pub(super) crawl_delay: Option<Duration>,
}

impl Robots {
  /// A host that cannot say what it allows allows nothing.
  pub(super) fn nothing_allowed() -> Self {
    Self {
      rules: vec![Rule {
        allows: false,
        path: "/".to_owned(),
      }],
      crawl_delay: None,
    }
  }

  /// The group for this robot, or else the one for all.
  pub(super) fn parse(text: &str) -> Self {
    let mut ours: Option<Self> = None;
    let mut everyones = Self::default();
    // Which of the two the lines are for, and whether the group's names are still coming.
    let (mut for_us, mut for_all, mut naming) = (false, false, false);
    for line in text.lines().take(100_000) {
      let line = line.split('#').next().unwrap_or_default();
      let Some((key, value)) = line.split_once(':') else {
        continue;
      };
      let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
      if key == "user-agent" {
        if !naming {
          (for_us, for_all, naming) = (false, false, true);
        }
        for_all |= value == "*";
        if value.to_ascii_lowercase().split('/').next() == Some(AGENT) {
          for_us = true;
          ours.get_or_insert_default();
        }
        continue;
      }
      naming = false;
      let rule = match key.as_str() {
        // An empty rule rules nothing out.
        "allow" | "disallow" if !value.is_empty() => Some(Rule {
          allows: key == "allow",
          path: value.to_owned(),
        }),
        _ => None,
      };
      let delay = (key == "crawl-delay")
        .then(|| value.parse::<f64>().ok())
        .flatten()
        .filter(|seconds| (0.0..=3600.0).contains(seconds))
        .map(Duration::from_secs_f64);
      let groups = [(for_us, ours.as_mut()), (for_all, Some(&mut everyones))];
      for (applies, group) in groups {
        if let (true, Some(group)) = (applies, group) {
          group.rules.extend(rule.clone());
          group.crawl_delay = delay.or(group.crawl_delay);
        }
      }
    }
    ours.unwrap_or(everyones)
  }

  /// Whether the path with its query may be read.
  pub(super) fn allows(&self, path: &str) -> bool {
    let path = if path.is_empty() { "/" } else { path };
    self
      .rules
      .iter()
      .filter(|rule| matches(&rule.path, path))
      .max_by_key(|rule| (rule.path.len(), rule.allows))
      .is_none_or(|rule| rule.allows)
  }
}

/// `*` stands for anything, and a `$` at the end for the end.
fn matches(pattern: &str, path: &str) -> bool {
  let (pattern, whole) = match pattern.strip_suffix('$') {
    Some(pattern) => (pattern, true),
    None => (pattern, false),
  };
  let mut parts = pattern.split('*');
  let Some(mut rest) = parts.next().and_then(|start| path.strip_prefix(start)) else {
    return false;
  };
  let parts: Vec<&str> = parts.collect();
  for (at, part) in parts.iter().enumerate() {
    if whole && at + 1 == parts.len() {
      return rest.ends_with(part);
    }
    match rest.split_once(part) {
      Some((_, after)) => rest = after,
      None => return false,
    }
  }
  !whole || rest.is_empty()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_group_for_this_robot_replaces_the_one_for_all() {
    let robots = Robots::parse(
      "User-agent: *\nDisallow: /\n\nUser-agent: other\nUser-agent: Ferridriver/1.0\nDisallow: /private # not here\nCrawl-delay: 1.5\n",
    );
    assert!(robots.allows("/"));
    assert!(!robots.allows("/private/x"));
    assert_eq!(robots.crawl_delay, Some(Duration::from_millis(1500)));
    assert!(!Robots::parse("User-agent: *\nDisallow: /").allows("/x"));
  }

  #[test]
  fn the_rule_that_names_more_of_the_path_wins() {
    let robots = Robots::parse(
      "User-agent: *\nDisallow: /shop\nAllow: /shop/public\nDisallow: /*.pdf$\nDisallow: /a*b*c\nAllow: /tie\nDisallow: /tie\nDisallow:\n",
    );
    assert!(!robots.allows("/shop/cart"));
    assert!(robots.allows("/shop/public/1"));
    assert!(!robots.allows("/files/x.pdf"));
    assert!(robots.allows("/files/x.pdf?download"));
    assert!(!robots.allows("/a-b-c"));
    assert!(robots.allows("/a-c"));
    assert!(robots.allows("/tie"));
    assert!(robots.allows("/"));
  }

  #[test]
  fn a_host_that_can_not_answer_allows_nothing() {
    assert!(!Robots::nothing_allowed().allows("/"));
    assert!(Robots::parse("<html>not found</html>").allows("/"));
  }
}
