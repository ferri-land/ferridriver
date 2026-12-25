//! What a Gherkin step calls the element a selector finds, in the words the
//! `{element}` parameter of `ferridriver-bdd` reads.

use ferridriver::selectors::{Engine, SelectorPart, parse};

/// The kind of element each role is. One that is told apart by its text, as a
/// row is, takes part of it for a name.
const KINDS: [(&str, &str); 38] = [
  ("alert", "alert"),
  ("article", "article"),
  ("banner", "header"),
  ("button", "button"),
  ("cell", "cell"),
  ("checkbox", "checkbox"),
  ("columnheader", "column header"),
  ("combobox", "field"),
  ("complementary", "sidebar"),
  ("contentinfo", "footer"),
  ("dialog", "dialog"),
  ("form", "form"),
  ("gridcell", "cell"),
  ("group", "section"),
  ("heading", "heading"),
  ("img", "image"),
  ("link", "link"),
  ("list", "list"),
  ("listitem", "list item"),
  ("main", "main content"),
  ("menu", "menu"),
  ("menuitem", "menu item"),
  ("navigation", "navigation"),
  ("option", "option"),
  ("progressbar", "progress bar"),
  ("radio", "radio button"),
  ("region", "section"),
  ("row", "row"),
  ("searchbox", "field"),
  ("slider", "slider"),
  ("spinbutton", "field"),
  ("status", "status"),
  ("switch", "switch"),
  ("tab", "tab"),
  ("table", "table"),
  ("tabpanel", "tab panel"),
  ("textbox", "field"),
  ("treeitem", "tree item"),
];

/// A `{string}` of a step with `text` in it, where `$` starts the name of a
/// remembered value.
#[must_use]
pub fn quoted(text: &str) -> String {
  let mut quoted = String::from("\"");
  let mut chars = text.chars().peekable();
  while let Some(c) = chars.next() {
    match c {
      '"' => quoted.push_str("\\\""),
      '\n' | '\r' => quoted.push(' '),
      '$'
        if chars
          .peek()
          .is_some_and(|c| *c == '$' || *c == '_' || c.is_alphanumeric()) =>
      {
        quoted.push_str("$$");
      },
      c => quoted.push(c),
    }
  }
  quoted.push('"');
  quoted
}

/// The phrase for what `selector` finds, such as `the "Pay" button`.
#[must_use]
pub fn phrase(selector: &str) -> String {
  named(selector).unwrap_or_else(|| format!("the element {}", quoted(selector)))
}

/// `None` if there are no words for a part of it.
fn named(selector: &str) -> Option<String> {
  let parsed = parse(selector).ok()?;
  let mut phrase = String::new();
  // The part that the ones after it say more about.
  let mut last: Option<Named> = None;
  for part in &parsed.parts {
    let earlier = match (&part.engine, &mut last) {
      (Engine::Nth, Some(named)) if named.nth.is_none() => {
        named.nth = Some(part.body.trim().parse().ok()?);
        continue;
      },
      (Engine::InternalHasText, Some(named)) if named.name.is_none() && named.by_text() => {
        named.name = Some(text_of(&part.body)?);
        continue;
      },
      (Engine::Other(engine), Some(named)) if engine == "internal:control" && part.body == "enter-frame" => {
        named.enter()?;
        continue;
      },
      _ => last.replace(Named::of(part)?),
    };
    if let Some(earlier) = earlier {
      phrase = earlier.within(&phrase)?;
    }
  }
  let last = last?;
  let what = last.words()?;
  Some(format!("the {what}{phrase}"))
}

struct Named {
  nth: Option<i32>,
  kind: &'static str,
  name: Option<String>,
}

impl Named {
  fn of(part: &SelectorPart) -> Option<Self> {
    let (kind, name) = match &part.engine {
      Engine::InternalRole => {
        let (role, rest) = part.body.split_once('[').unwrap_or((&part.body, ""));
        let (_, kind) = KINDS.iter().find(|(known, _)| *known == role.trim())?;
        let name = match rest.strip_prefix("name=") {
          Some(name) => Some(text_of(name.strip_suffix(']')?)?),
          None if rest.is_empty() => None,
          // A state is no name.
          None => return None,
        };
        (*kind, name)
      },
      Engine::InternalLabel => ("field", Some(text_of(&part.body)?)),
      Engine::InternalText => ("text", Some(text_of(&part.body)?)),
      Engine::InternalAttr => {
        let (attribute, value) = part.body.strip_prefix('[')?.strip_suffix(']')?.split_once('=')?;
        let kind = match attribute {
          "placeholder" => "field",
          "alt" => "image",
          _ => return None,
        };
        (kind, Some(text_of(value)?))
      },
      Engine::InternalTestId => {
        let (attribute, value) = part.body.strip_prefix('[')?.strip_suffix(']')?.split_once('=')?;
        let value = text_of(value)?;
        let plain = !value.contains(['\'', '\\']);
        ("element", Some(plain.then(|| format!("[{attribute}='{value}']"))?))
      },
      Engine::Css => ("element", Some(part.body.clone())),
      _ => return None,
    };
    Some(Self { nth: None, kind, name })
  }

  fn by_text(&self) -> bool {
    matches!(self.kind, "alert" | "article" | "cell" | "list item" | "row" | "status")
  }

  /// It is a frame, and what comes next is in it.
  fn enter(&mut self) -> Option<()> {
    let selector = self.name.take().filter(|_| self.kind == "element")?;
    self.name = match selector.strip_prefix("iframe")? {
      "" => None,
      named => {
        let (_, name) = named.strip_prefix('[')?.strip_suffix(']')?.split_once('=')?;
        if !["name=", "title="].iter().any(|known| named.contains(known)) {
          return None;
        }
        Some(name.trim_matches(['"', '\'']).to_string())
      },
    };
    self.kind = "frame";
    Some(())
  }

  /// ` in the "Cart" section`, and what that is in.
  fn within(&self, outer: &str) -> Option<String> {
    let words = self.words()?;
    (self.kind != "text").then(|| format!(" in the {words}{outer}"))
  }

  fn words(&self) -> Option<String> {
    let nth = match self.nth {
      None => String::new(),
      Some(0) => "first ".to_string(),
      Some(-1) => "last ".to_string(),
      Some(nth) if nth > 0 => format!("{} ", ordinal(nth + 1)),
      Some(_) => return None,
    };
    let kind = self.kind;
    Some(match &self.name {
      Some(name) if matches!(kind, "text" | "element") => format!("{nth}{kind} {}", quoted(name)),
      Some(name) => format!("{nth}{} {kind}", quoted(name)),
      None => format!("{nth}{kind}"),
    })
  }
}

fn ordinal(number: i32) -> String {
  let suffix = match (number % 10, number % 100) {
    (_, 11..=13) => "th",
    (1, _) => "st",
    (2, _) => "nd",
    (3, _) => "rd",
    _ => "th",
  };
  format!("{number}{suffix}")
}

/// The text of a matcher such as `"Pay"i`. There are no words for a pattern.
fn text_of(matcher: &str) -> Option<String> {
  let matcher = matcher.trim();
  let quoted = matcher.strip_suffix(['i', 's']).unwrap_or(matcher);
  serde_json::from_str(quoted).ok()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_selector_is_told_as_a_person_would() {
    let told = [
      (r#"internal:role=button[name="Pay"i]"#, r#"the "Pay" button"#),
      (r#"internal:label="Email"i"#, r#"the "Email" field"#),
      (r#"internal:attr=[placeholder="Search"i]"#, r#"the "Search" field"#),
      (r#"internal:text="Say \"hi\""i"#, r#"the text "Say \"hi\"""#),
      (
        r#"internal:testid=[data-testid="pay"s]"#,
        r#"the element "[data-testid='pay']""#,
      ),
      ("#total", r##"the element "#total""##),
      (
        r#"internal:role=region[name="Cart"i] >> internal:role=button[name="Delete"i] >> nth=1"#,
        r#"the 2nd "Delete" button in the "Cart" section"#,
      ),
      (
        r#"internal:role=row >> internal:has-text="Ada"i >> internal:role=checkbox"#,
        r#"the checkbox in the "Ada" row"#,
      ),
      (
        r#"iframe[name="card"] >> internal:control=enter-frame >> internal:label="Number"i"#,
        r#"the "Number" field in the "card" frame"#,
      ),
      (
        "#pay >> internal:control=enter-frame >> button",
        r##"the element "#pay >> internal:control=enter-frame >> button""##,
      ),
      (
        "internal:role=button[name=/pay/i]",
        r#"the element "internal:role=button[name=/pay/i]""#,
      ),
    ];
    for (selector, expected) in told {
      assert_eq!(phrase(selector), expected);
    }
  }

  #[test]
  fn a_dollar_in_a_text_is_no_name_of_a_value() {
    assert_eq!(quoted("$5 for $name, $"), r#""$$5 for $$name, $""#);
  }
}
