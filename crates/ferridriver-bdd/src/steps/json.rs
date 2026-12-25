//! JSON a step expects in other JSON.

use serde_json::Value;

use crate::step::StepError;

/// The JSON that follows a step.
pub(super) fn parse(docstring: Option<&str>) -> Result<Value, StepError> {
  let text = docstring.ok_or_else(|| StepError::from("the JSON has to follow the step"))?;
  serde_json::from_str(text).map_err(|e| StepError::from(format!("what follows the step is not JSON: {e}")))
}

/// What `actual` lacks of `expected`, `None` if it is all there. An object may
/// have more fields; a list may not have more items.
pub(super) fn missing(actual: &Value, expected: &Value) -> Option<String> {
  fn at(path: &str, actual: &Value, expected: &Value) -> Option<String> {
    let place = if path.is_empty() { "the JSON" } else { path };
    match (actual, expected) {
      (Value::Object(actual), Value::Object(expected)) => expected.iter().find_map(|(name, expected)| {
        let path = if path.is_empty() {
          name.clone()
        } else {
          format!("{path}.{name}")
        };
        match actual.get(name) {
          Some(actual) => at(&path, actual, expected),
          None => Some(format!("{path} is missing")),
        }
      }),
      (Value::Array(actual), Value::Array(expected)) if actual.len() == expected.len() => {
        let items = actual.iter().zip(expected).enumerate();
        let mut wrong =
          items.filter_map(|(index, (actual, expected))| at(&format!("{path}[{index}]"), actual, expected));
        wrong.next()
      },
      (Value::Array(actual), Value::Array(expected)) => {
        Some(format!("{place} has {} items, not {}", actual.len(), expected.len()))
      },
      (actual, expected) => (actual != expected).then(|| format!("{place} is {actual}, not {expected}")),
    }
  }
  at("", actual, expected)
}

/// What is at `path`, such as `items[0].name`.
pub(super) fn field<'v>(value: &'v Value, path: &str) -> Option<&'v Value> {
  path.split('.').try_fold(value, |value, part| {
    let (name, indices) = part
      .split_once('[')
      .map_or((part, ""), |(name, indices)| (name, indices));
    let value = if name.is_empty() { value } else { value.get(name)? };
    let indices = indices.split('[').filter(|index| !index.is_empty());
    indices
      .map(|index| index.trim_end_matches(']').parse::<usize>())
      .try_fold(value, |value, index| value.get(index.ok()?))
  })
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  #[test]
  fn an_object_may_have_more_and_a_list_may_not() {
    let actual = json!({ "id": 7, "items": [{ "name": "tea", "count": 2 }] });
    assert_eq!(missing(&actual, &json!({ "items": [{ "name": "tea" }] })), None);
    let of = |expected: Value| missing(&actual, &expected).expect("something is missing");
    assert_eq!(
      of(json!({ "items": [{ "name": "cup" }] })),
      r#"items[0].name is "tea", not "cup""#
    );
    assert_eq!(of(json!({ "items": [] })), "items has 1 items, not 0");
    assert_eq!(of(json!({ "total": 1 })), "total is missing");
    assert_eq!(of(json!([])), format!("the JSON is {actual}, not []"));
  }

  #[test]
  fn a_field_is_found_by_its_path() {
    let value = json!({ "items": [{ "tags": ["a", "b"] }] });
    assert_eq!(field(&value, "items[0].tags[1]"), Some(&json!("b")));
    assert_eq!(field(&value, "items[1]"), None);
    assert_eq!(field(&json!([1, 2]), "[1]"), Some(&json!(2)));
  }
}
