//! What a step calls something on the page: `the "Pay" button`, `the 2nd
//! "Delete" button in the "Cart" section`, `the "Card number" field in the
//! "Payment" frame`. It is found the way a person would find it, by its role
//! and name or its label, and has to be the only one.
//!
//! `{element}` and `{elements}` are parameter types, so steps of your own take
//! the same phrases.

use std::fmt;
use std::sync::{Arc, LazyLock};

use ferridriver::Locator;
use ferridriver::frame::Frame;
use ferridriver::options::{Role, StringOrRegex};

use crate::param_type::ParameterTypeRegistration;
use crate::step::{FromStepParam, StepError, StepParam};
use crate::world::BrowserWorld;

/// Which of several.
const ORDINAL: &str = "(?:first|last|[0-9]+(?:st|nd|rd|th))";

/// A name, in the double quotes a `{string}` has.
const NAME: &str = r#""(?:[^"\\]|\\.)*""#;

/// How the kinds of element are found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
  /// The accessible name, whole.
  Name(&'static [&'static str]),
  /// The text in it, as what these hold is not a name.
  Text(&'static [&'static str]),
  /// The label of a form control that these selectors are of.
  Label(&'static str),
  Dialog,
  Frame,
}

/// What a value is put in. What is only on or off has kinds of its own, and
/// often a label that a field has too.
pub(crate) const CONTROLS: &str = "input:not([type=checkbox], [type=radio], [type=button], [type=submit], \
                        [type=reset], [type=image], [type=hidden]), textarea, select, [contenteditable], [role=textbox], [role=searchbox], \
                        [role=combobox], [role=spinbutton], [role=slider]";

/// What a kind of element is called, one and several of it.
const KINDS: [(&str, &str, By); 36] = [
  ("button", "buttons", By::Name(&["button"])),
  ("link", "links", By::Name(&["link"])),
  ("field", "fields", By::Label(CONTROLS)),
  (
    "dropdown",
    "dropdowns",
    By::Label("select, [role=combobox], [role=listbox]"),
  ),
  ("checkbox", "checkboxes", By::Name(&["checkbox"])),
  ("radio button", "radio buttons", By::Name(&["radio"])),
  ("switch", "switches", By::Name(&["switch"])),
  ("slider", "sliders", By::Name(&["slider"])),
  ("option", "options", By::Name(&["option"])),
  ("heading", "headings", By::Name(&["heading"])),
  ("image", "images", By::Name(&["img"])),
  ("tab", "tabs", By::Name(&["tab"])),
  ("tab panel", "tab panels", By::Name(&["tabpanel"])),
  ("menu", "menus", By::Name(&["menu", "menubar"])),
  (
    "menu item",
    "menu items",
    By::Name(&["menuitem", "menuitemcheckbox", "menuitemradio"]),
  ),
  ("dialog", "dialogs", By::Dialog),
  ("section", "sections", By::Name(&["region", "group"])),
  ("form", "forms", By::Name(&["form"])),
  ("navigation", "navigations", By::Name(&["navigation"])),
  ("header", "headers", By::Name(&["banner"])),
  ("footer", "footers", By::Name(&["contentinfo"])),
  ("main content", "main contents", By::Name(&["main"])),
  ("sidebar", "sidebars", By::Name(&["complementary"])),
  ("toolbar", "toolbars", By::Name(&["toolbar"])),
  ("list", "lists", By::Name(&["list", "listbox"])),
  ("list item", "list items", By::Text(&["listitem"])),
  ("table", "tables", By::Name(&["table", "grid", "treegrid"])),
  ("row", "rows", By::Text(&["row"])),
  ("cell", "cells", By::Text(&["cell", "gridcell"])),
  ("column header", "column headers", By::Name(&["columnheader"])),
  ("article", "articles", By::Text(&["article"])),
  ("tree item", "tree items", By::Name(&["treeitem"])),
  ("alert", "alerts", By::Text(&["alert"])),
  ("status", "statuses", By::Text(&["status"])),
  ("progress bar", "progress bars", By::Name(&["progressbar"])),
  ("frame", "frames", By::Frame),
];

/// Part of a phrase: the thing itself, or one it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
  /// Which of several, from 0, and from -1 at the end.
  nth: Option<i32>,
  what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum What {
  Kind {
    kind: &'static str,
    by: By,
    name: Option<String>,
  },
  /// `the text "Welcome"`.
  Text(String),
  /// `the element "#total"`, by selector.
  Selector(String),
}

/// Something on a page, as a step names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
  phrase: String,
  /// The thing first, what it is in after it.
  parts: Vec<Part>,
}

impl fmt::Display for Element {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(&self.phrase)
  }
}

/// `kinds` as the alternatives of a regular expression, the longest first: a
/// `list item` is no `list`.
fn alternatives(kinds: impl Iterator<Item = &'static str>) -> String {
  let mut kinds: Vec<&str> = kinds.collect();
  kinds.sort_by_key(|kind| std::cmp::Reverse(kind.len()));
  kinds.join("|")
}

/// The regular expression of what a thing is in.
fn places() -> String {
  let kinds = alternatives(KINDS.iter().map(|(one, ..)| *one));
  format!("(?: (?:in|of|on) the (?:{ORDINAL} )?(?:{NAME} (?:{kinds})|element {NAME}|(?:{kinds})))*")
}

static ELEMENT: LazyLock<String> = LazyLock::new(|| {
  let kinds = alternatives(KINDS.iter().map(|(one, ..)| *one));
  format!(
    "(?:the|an?) (?:{ORDINAL} )?(?:{NAME} (?:{kinds})|(?:text|element) {NAME}|(?:{kinds})){}",
    places()
  )
});

static ELEMENTS: LazyLock<String> = LazyLock::new(|| {
  let kinds = alternatives(KINDS.iter().flat_map(|(one, several, _)| [*one, *several]));
  format!("(?:(?:{NAME} )?(?:{kinds})|elements? {NAME}){}", places())
});

inventory::submit! {
  ParameterTypeRegistration { name: "element", file: file!(), regex: || ELEMENT.clone(), transformer_factory: Some(|| Arc::new(as_param)) }
}

inventory::submit! {
  ParameterTypeRegistration { name: "elements", file: file!(), regex: || ELEMENTS.clone(), transformer_factory: Some(|| Arc::new(as_param)) }
}

/// What a step is given for `phrase`.
fn as_param(phrase: &str) -> StepParam {
  match Element::parse(phrase) {
    Ok(element) => StepParam::Element(element),
    Err(_) => StepParam::String(phrase.to_string()),
  }
}

/// Reads a phrase from the left.
struct Reader<'a> {
  rest: &'a str,
}

impl Reader<'_> {
  fn eat(&mut self, word: &str) -> bool {
    let rest = self.rest.strip_prefix(word);
    let whole = rest.filter(|rest| rest.is_empty() || rest.starts_with(' ') || word.ends_with(' '));
    if let Some(rest) = whole {
      self.rest = rest.trim_start();
    }
    whole.is_some()
  }

  fn name(&mut self) -> Option<String> {
    let mut name = String::new();
    let mut chars = self.rest.strip_prefix('"')?.char_indices();
    while let Some((at, c)) = chars.next() {
      match c {
        '"' => {
          self.rest = self.rest.get(at + 2..)?.trim_start();
          return Some(name);
        },
        '\\' => match chars.next()?.1 {
          '"' => name.push('"'),
          other => name.extend(['\\', other]),
        },
        c => name.push(c),
      }
    }
    None
  }

  fn nth(&mut self) -> Option<i32> {
    for (word, nth) in [("first", 0), ("last", -1)] {
      if self.eat(word) {
        return Some(nth);
      }
    }
    let (word, _) = self.rest.split_once(' ')?;
    let digits = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let nth = digits.parse::<i32>().ok().filter(|_| digits.len() + 2 == word.len())?;
    self.eat(word);
    Some(nth - 1)
  }

  fn kind(&mut self) -> Option<(&'static str, By)> {
    let named = KINDS
      .iter()
      .flat_map(|(one, several, by)| [(*one, *one, *by), (*several, *one, *by)]);
    let mut named: Vec<(&str, &'static str, By)> = named.collect();
    named.sort_by_key(|(word, ..)| std::cmp::Reverse(word.len()));
    let (_, kind, by) = named.into_iter().find(|(word, ..)| self.eat(word))?;
    Some((kind, by))
  }

  fn part(&mut self) -> Option<Part> {
    let nth = self.nth();
    let what = if self.eat("text") {
      What::Text(self.name()?)
    } else if self.eat("elements") || self.eat("element") {
      What::Selector(self.name()?)
    } else {
      let name = self.name();
      let (kind, by) = self.kind()?;
      What::Kind { kind, by, name }
    };
    Some(Part { nth, what })
  }
}

impl Element {
  /// # Errors
  ///
  /// When `phrase` names no element.
  pub fn parse(phrase: &str) -> Result<Self, StepError> {
    let mut reader = Reader { rest: phrase.trim() };
    let mut read = || {
      let _ = reader.eat("the") || reader.eat("an") || reader.eat("a");
      let mut parts = vec![reader.part()?];
      while !reader.rest.is_empty() {
        let within = ["in the", "of the", "on the"].iter().any(|word| reader.eat(word));
        parts.push(within.then(|| reader.part()).flatten()?);
      }
      Some(parts)
    };
    let parts = read().ok_or_else(|| StepError::from(format!("{phrase} does not name an element")))?;
    Ok(Self {
      phrase: phrase.trim().to_string(),
      parts,
    })
  }

  /// The selector that finds it on the page of `frame`.
  #[must_use]
  pub fn selector(&self, frame: &Frame) -> String {
    let mut selector = String::new();
    // What is in a frame is found there on its own.
    let mut within: Option<Locator> = None;
    for part in self.parts.iter().rev() {
      let found = part.find(frame, within.as_ref());
      if matches!(part.what, What::Kind { by: By::Frame, .. }) {
        selector += found.selector();
        selector += " >> internal:control=enter-frame >> ";
        within = None;
      } else {
        within = Some(found);
      }
    }
    match within {
      Some(found) => selector + found.selector(),
      // A frame itself is the element that holds it.
      None => selector
        .strip_suffix(" >> internal:control=enter-frame >> ")
        .unwrap_or(&selector)
        .to_string(),
    }
  }

  /// Where it is on the page a scenario is at. It has to be the only one.
  ///
  /// # Errors
  ///
  /// When the scenario did not request browser fixtures.
  pub fn locate(&self, world: &BrowserWorld) -> Result<Locator, StepError> {
    let frame = world.page()?.main_frame();
    Ok(frame.locator(self.selector(&frame)).strict(true))
  }
}

/// The start of a locator: the page, or what it is within.
macro_rules! from {
  ($frame:ident, $within:ident . $method:ident ( $($argument:expr),* )) => {
    match $within {
      Some(within) => within.$method($($argument),*),
      None => $frame.$method($($argument),*),
    }
  };
}

impl Part {
  fn find(&self, frame: &Frame, within: Option<&Locator>) -> Locator {
    let any = |found: Vec<Locator>| {
      let mut found = found.into_iter();
      let first = found.next().unwrap_or_else(|| frame.locator("css=:not(*)"));
      found.fold(first, |all, more| all.or(&more))
    };
    let role = |role: &str| from!(frame, within.get_by_role(Role::from(role)));
    let located = match &self.what {
      What::Selector(selector) => from!(frame, within.locator(selector.as_str())),
      What::Text(text) => from!(frame, within.get_by_text(text.as_str())).into_locator(),
      What::Kind { by, name, .. } => match (by, name) {
        (By::Name(roles) | By::Text(roles), None) => any(roles.iter().map(|kind| role(kind).into_locator()).collect()),
        (By::Name(roles), Some(name)) => any(
          roles
            .iter()
            .map(|kind| role(kind).name(name.as_str()).exact(true).into_locator())
            .collect(),
        ),
        (By::Text(roles), Some(text)) => any(
          roles
            .iter()
            .map(|kind| {
              role(kind)
                .into_locator()
                .filter()
                .has_text(text.as_str())
                .into_locator()
            })
            .collect(),
        ),
        (By::Label(controls), None) => from!(frame, within.locator(*controls)),
        (By::Label(controls), Some(label)) => {
          let labelled = from!(frame, within.get_by_label(labelled(label))).into_locator();
          let hinted = from!(frame, within.get_by_placeholder(label.as_str()))
            .exact(true)
            .into_locator();
          labelled.or(&hinted).and(frame.locator(*controls))
        },
        (By::Dialog, None) => any(vec![role("dialog").into_locator(), role("alertdialog").into_locator()]),
        (By::Dialog, Some(name)) => {
          // Many have a heading and no name.
          let heading = || {
            frame
              .get_by_role(Role::Heading)
              .name(name.as_str())
              .exact(true)
              .into_locator()
          };
          let of = |kind: &str| {
            [
              role(kind).name(name.as_str()).exact(true).into_locator(),
              role(kind).into_locator().filter().has(heading()).into_locator(),
            ]
          };
          any(of("dialog").into_iter().chain(of("alertdialog")).collect())
        },
        (By::Frame, None) => from!(frame, within.locator("iframe")),
        (By::Frame, Some(name)) => {
          let name = serde_json::Value::from(name.as_str());
          let selector = format!("iframe[title={name}], iframe[name={name}], iframe[aria-label={name}]");
          from!(frame, within.locator(selector.as_str()))
        },
      },
    };
    match self.nth {
      Some(nth) => located.nth(nth),
      None => located,
    }
  }
}

/// A label is `text`, with or without the mark of a required field or a colon.
pub(crate) fn labelled(text: &str) -> StringOrRegex {
  StringOrRegex::regex(format!(r"^\s*{}\s*[*:]?\s*$", regex::escape(text)), "")
}

impl FromStepParam for Element {
  fn from_step_param(param: Option<&StepParam>, index: usize) -> Result<Self, StepError> {
    match param {
      Some(StepParam::Element(element)) => Ok(element.clone()),
      param => Self::parse(&String::from_step_param(param, index)?),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn kind(phrase: &str) -> (Option<i32>, &'static str, Option<String>) {
    let element = Element::parse(phrase).expect(phrase);
    let Part {
      nth,
      what: What::Kind { kind, name, .. },
    } = element.parts[0].clone()
    else {
      panic!("{phrase} is of no kind");
    };
    (nth, kind, name)
  }

  #[test]
  fn a_phrase_says_which_what_and_where() {
    let named = |name: &str| Some(name.to_string());
    assert_eq!(kind(r#"the "Pay" button"#), (None, "button", named("Pay")));
    assert_eq!(kind(r#"a "Say \"hi\"" link"#), (None, "link", named(r#"Say "hi""#)));
    assert_eq!(
      kind(r#"the 2nd "Delete" menu item"#),
      (Some(1), "menu item", named("Delete"))
    );
    assert_eq!(kind("the last list item"), (Some(-1), "list item", None));
    assert_eq!(kind("the dialog"), (None, "dialog", None));
    let element = Element::parse(r#"the "Remove" button in the "Ada" row of the first table"#).expect("an element");
    assert_eq!(element.parts.len(), 3);
    assert_eq!(element.parts[2].nth, Some(0));
    assert_eq!(
      Element::parse(r##"the element "#total""##).expect("an element").parts[0].what,
      What::Selector("#total".into())
    );
    for wrong in ["the thing", r#"the "Pay""#, r#"the "Pay" button at the top"#, ""] {
      assert!(Element::parse(wrong).is_err(), "{wrong}");
    }
  }

  #[test]
  fn what_the_expressions_match_is_read() {
    let one = regex::Regex::new(&format!("^{}$", *ELEMENT)).expect("a regular expression");
    let several = regex::Regex::new(&format!("^{}$", *ELEMENTS)).expect("a regular expression");
    for (word, plural, _) in KINDS {
      for phrase in [
        format!("the {word}"),
        format!(r#"the "Name" {word} in the 3rd {word}"#),
        format!(r#"an "In the row" {word} on the "Side" section"#),
      ] {
        assert!(one.is_match(&phrase), "{phrase}");
        assert_eq!(kind(&phrase).1, word, "{phrase}");
      }
      let phrase = format!(r#""Name" {plural} in the "Cart" section"#);
      assert!(several.is_match(&phrase), "{phrase}");
      assert_eq!(kind(&phrase).1, word, "{phrase}");
    }
  }
}
