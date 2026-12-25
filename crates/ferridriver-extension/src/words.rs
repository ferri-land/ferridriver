//! The words after a command, read by the schema of its input.

use std::fmt::Write as _;

use serde_json::{Map, Value as Json};

use crate::declaration::CommandDeclaration;

/// Read `words` as an object of `schema`: `--name value`, `--name=value`, `--name`
/// and `--no-name` for a boolean, one more `--name value` for each entry of a list,
/// and words without a name for what is required and not named, in its order.
///
/// Whether the object is what the schema wants is for its validator.
pub(crate) fn read(schema: &Json, words: Vec<String>) -> Result<Json, String> {
  let empty = Map::new();
  let properties = schema.get("properties").and_then(Json::as_object).unwrap_or(&empty);
  let required = schema.get("required").and_then(Json::as_array);
  let required = required.into_iter().flatten().filter_map(Json::as_str);
  let mut input = Map::new();
  let mut unnamed = Vec::new();
  let mut words = words.into_iter();
  while let Some(word) = words.next() {
    let Some(flag) = word.strip_prefix("--") else {
      unnamed.push(word);
      continue;
    };
    if flag.is_empty() {
      unnamed.extend(words.by_ref());
      break;
    }
    let (name, inline) = match flag.split_once('=') {
      Some((name, value)) => (name, Some(value.to_owned())),
      None => (flag, None),
    };
    let denied = name
      .strip_prefix("no-")
      .filter(|name| is(properties.get(*name), "boolean"));
    if let Some(name) = denied.filter(|_| !properties.contains_key(name) && inline.is_none()) {
      input.insert(name.to_owned(), Json::Bool(false));
      continue;
    }
    let property = properties.get(name).ok_or_else(|| format!("there is no `--{name}`"))?;
    let value = match inline {
      Some(value) => value,
      None if is(Some(property), "boolean") => "true".to_owned(),
      None => words.next().ok_or_else(|| format!("`--{name}` needs a value"))?,
    };
    put(&mut input, name, property, &value)?;
  }
  let mut open: Vec<&str> = required.filter(|name| !input.contains_key(*name)).collect();
  open.reverse();
  for word in unnamed {
    let Some(name) = open.last().copied() else {
      return Err(format!("`{word}` is one word too many"));
    };
    let property = properties.get(name).unwrap_or(&Json::Null);
    put(&mut input, name, property, &word)?;
    // A list takes all the rest.
    if !is(Some(property), "array") {
      open.pop();
    }
  }
  Ok(Json::Object(input))
}

fn is(property: Option<&Json>, kind: &str) -> bool {
  match property.and_then(|property| property.get("type")) {
    Some(Json::String(one)) => one == kind,
    Some(Json::Array(any)) => any.iter().any(|one| one == kind),
    _ => false,
  }
}

fn put(input: &mut Map<String, Json>, name: &str, property: &Json, word: &str) -> Result<(), String> {
  if is(Some(property), "array") {
    let value = value_of(property.get("items"), word, name)?;
    if let Json::Array(list) = input.entry(name).or_insert_with(|| Json::Array(Vec::new())) {
      list.push(value);
    }
    return Ok(());
  }
  if input.contains_key(name) {
    return Err(format!("`{name}` is given twice"));
  }
  input.insert(name.to_owned(), value_of(Some(property), word, name)?);
  Ok(())
}

fn value_of(property: Option<&Json>, word: &str, name: &str) -> Result<Json, String> {
  let wants = |kind: &str| is(property, kind);
  if wants("string") {
    return Ok(Json::from(word));
  }
  let kinds = [
    ("integer", "a whole number"),
    ("number", "a number"),
    ("boolean", "true or false"),
    ("object", "JSON"),
  ];
  let Some((kind, expected)) = kinds.into_iter().find(|(kind, _)| wants(kind)) else {
    return Ok(Json::from(word));
  };
  let read: Option<Json> = serde_json::from_str(word).ok();
  let read = read.filter(|value| match kind {
    "integer" => value.is_i64() || value.is_u64(),
    "number" => value.is_number(),
    "boolean" => value.is_boolean(),
    _ => value.is_object(),
  });
  read.ok_or_else(|| format!("`{name}` has to be {expected}, not `{word}`"))
}

/// How a command is written.
#[must_use]
pub fn usage(extension: &str, command: &CommandDeclaration) -> String {
  let mut text = format!(
    "{}\n\nUsage: ferridriver ext run {extension} {}",
    command.description, command.name
  );
  let Some(schema) = &command.input else {
    text.push_str(" [words]...");
    return text;
  };
  let empty = Map::new();
  let properties = schema.get("properties").and_then(Json::as_object).unwrap_or(&empty);
  let required = schema.get("required").and_then(Json::as_array);
  let required: Vec<&str> = required.into_iter().flatten().filter_map(Json::as_str).collect();
  for name in &required {
    let more = if is(properties.get(*name), "array") { "..." } else { "" };
    let _ = write!(text, " <{name}>{more}");
  }
  if properties.len() > required.len() {
    text.push_str(" [options]");
  }
  if !properties.is_empty() {
    text.push('\n');
  }
  let shown = properties.iter().map(|(name, property)| {
    let value = if is(Some(property), "boolean") { "" } else { " <value>" };
    (format!("--{name}{value}"), property)
  });
  let shown: Vec<_> = shown.collect();
  let width = shown.iter().map(|(flag, _)| flag.len()).max().unwrap_or(0);
  for (flag, property) in shown {
    let _ = write!(text, "\n  {flag:<width$}");
    if let Some(description) = property.get("description").and_then(Json::as_str) {
      let _ = write!(text, "  {description}");
    }
    if let Some(choices) = property.get("enum").and_then(Json::as_array) {
      let choices: Vec<String> = choices
        .iter()
        .map(|choice| choice.as_str().map_or_else(|| choice.to_string(), str::to_owned))
        .collect();
      let _ = write!(text, "  [{}]", choices.join(", "));
    }
    if let Some(default) = property.get("default") {
      let _ = write!(text, "  (default {default})");
    }
  }
  text
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  fn words(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_owned).collect()
  }

  fn schema() -> Json {
    json!({ "type": "object", "required": ["env", "service"], "properties": {
      "env": { "type": "string", "enum": ["staging", "production"], "description": "Where to" },
      "service": { "type": "array", "items": { "type": "string" } },
      "replicas": { "type": "integer", "default": 1 },
      "dry": { "type": "boolean" },
      "ratio": { "type": "number" },
      "labels": { "type": "object" },
    } })
  }

  #[test]
  fn words_are_read_by_the_schema() {
    for (line, expected) in [
      (
        "staging web api",
        json!({ "env": "staging", "service": ["web", "api"] }),
      ),
      (
        "--service web staging --replicas 3",
        json!({ "env": "staging", "service": ["web"], "replicas": 3 }),
      ),
      (
        "--env=staging --dry --ratio 0.5",
        json!({ "env": "staging", "dry": true, "ratio": 0.5 }),
      ),
      ("--no-dry --dry=false", json!(null)),
      ("--no-dry", json!({ "dry": false })),
      ("--labels {\"a\":1}", json!({ "labels": { "a": 1 } })),
      ("staging -- --dry", json!({ "env": "staging", "service": ["--dry"] })),
    ] {
      match read(&schema(), words(line)) {
        Ok(input) => assert_eq!(input, expected, "{line}"),
        Err(problem) => assert!(expected.is_null(), "{line}: {problem}"),
      }
    }
  }

  #[test]
  fn what_does_not_fit_is_named() {
    let only = json!({ "type": "object", "required": ["env"], "properties": { "env": { "type": "string" }, "n": { "type": "integer" } } });
    for (line, problem) in [
      ("--nope 1", "there is no `--nope`"),
      ("--n", "`--n` needs a value"),
      ("--n many", "`n` has to be a whole number, not `many`"),
      ("--n 1.5", "`n` has to be a whole number, not `1.5`"),
      ("--n 1 --n 2", "`n` is given twice"),
      ("staging extra", "`extra` is one word too many"),
    ] {
      assert_eq!(read(&only, words(line)), Err(problem.to_owned()), "{line}");
    }
  }
}
