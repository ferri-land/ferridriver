//! What to extract, as someone writes it: a selector for each field, or a JSON Schema.

use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::PageText;
use super::RenderOptions;
use super::metadata::Metadata;
use super::table::ExtractedTable;
use crate::error::{FerriError, Result};

/// How deep fields go into each other.
const MAX_DEPTH: usize = 24;

/// The keys of an object that describes a field, rather than being one with fields.
const DESCRIBES: &[&str] = &[
  "selector",
  "all",
  "attribute",
  "type",
  "fields",
  "regex",
  "group",
  "replace",
  "default",
  "required",
];

/// What [`Page::extract`](crate::Page::extract) is to answer with. Made from JSON:
///
/// - `"h1"` is the text of the first match, `"a@href"` an attribute of it.
/// - `["li"]`, or `[{ ... }]`, is a list of every match.
/// - `{ "selector", "type", "attribute", "fields", "regex", "group", "replace",
///   "default", "required", "all" }` says more. `type` is `text`, `markdown`, `html`,
///   `outerHtml`, `url`, `value`, `number`, `integer`, `boolean`, `json` or `count`.
/// - any other object groups fields.
/// - a JSON Schema of an object, each property with a `selector` beside its type.
///   A property without one is looked for in what the page says about itself.
#[derive(Debug, Clone)]
pub struct ExtractSpec {
  written: Value,
  parsed: std::result::Result<Field, String>,
  schema: Option<Value>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Read {
  #[default]
  Text,
  Markdown,
  Html,
  OuterHtml,
  Attribute,
  Fields,
  Exists,
  Count,
  Value,
  Url,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Convert {
  #[default]
  None,
  Number,
  Integer,
  Boolean,
  Json,
}

#[derive(Debug, Clone, Default)]
struct Field {
  selector: Option<String>,
  all: bool,
  read: Read,
  attribute: Option<String>,
  fields: Vec<(String, Field)>,
  regex: Option<Regex>,
  group: Option<usize>,
  replace: Option<String>,
  convert: Convert,
  default: Option<Value>,
  required: bool,
  /// The name to look for in what the page says about itself, for a property of a
  /// schema that has no selector.
  named: Option<String>,
}

impl From<Value> for ExtractSpec {
  fn from(spec: Value) -> Self {
    let schema = is_schema(&spec).then(|| spec.clone());
    let parsed = if schema.is_some() {
      Field::of_schema(&spec, "$", None, 0)
    } else {
      Field::parse(&spec, "$", 0)
    };
    Self {
      written: spec,
      parsed,
      schema,
    }
  }
}

impl From<&Value> for ExtractSpec {
  fn from(spec: &Value) -> Self {
    spec.clone().into()
  }
}

impl From<&str> for ExtractSpec {
  fn from(selector: &str) -> Self {
    Value::from(selector).into()
  }
}

fn is_schema(spec: &Value) -> bool {
  let typed = spec.get("type").and_then(Value::as_str);
  spec.get("$schema").is_some()
    || (typed == Some("object") && spec.get("properties").is_some_and(Value::is_object))
    || (typed == Some("array") && spec.get("items").is_some_and(Value::is_object))
}

impl Field {
  fn parse(spec: &Value, path: &str, depth: usize) -> std::result::Result<Self, String> {
    if depth > MAX_DEPTH {
      return Err(format!("{path}: fields go deeper than {MAX_DEPTH}"));
    }
    match spec {
      Value::String(selector) => Self::of_selector(selector, path),
      Value::Array(items) => match items.as_slice() {
        [item] => Ok(Self {
          all: true,
          ..Self::parse(item, path, depth + 1)?
        }),
        _ => Err(format!("{path}: a list holds what each of its items is, once")),
      },
      Value::Object(object) if describes(object) => Self::described(object, path, depth),
      Value::Object(object) => Ok(Self {
        read: Read::Fields,
        fields: Self::parse_fields(object, path, depth)?,
        ..Self::default()
      }),
      _ => Err(format!("{path}: a field is a selector, a list, or an object")),
    }
  }

  fn parse_fields(
    fields: &Map<String, Value>,
    path: &str,
    depth: usize,
  ) -> std::result::Result<Vec<(String, Self)>, String> {
    fields
      .iter()
      .map(|(name, spec)| Ok((name.clone(), Self::parse(spec, &format!("{path}.{name}"), depth + 1)?)))
      .collect()
  }

  fn of_selector(selector: &str, path: &str) -> std::result::Result<Self, String> {
    let (selector, attribute) = split_attribute(selector);
    if selector.is_empty() && attribute.is_none() {
      return Err(format!("{path}: the selector is empty"));
    }
    let mut field = Self {
      selector: Some(selector.to_owned()).filter(|selector| !selector.is_empty()),
      ..Self::default()
    };
    if let Some(attribute) = attribute {
      field.read_attribute(attribute);
    }
    Ok(field)
  }

  /// An address is of use only in full.
  fn read_attribute(&mut self, attribute: &str) {
    self.read = if matches!(attribute, "href" | "src" | "action" | "poster") {
      Read::Url
    } else {
      Read::Attribute
    };
    self.attribute = Some(attribute.to_owned());
  }

  fn described(spec: &Map<String, Value>, path: &str, depth: usize) -> std::result::Result<Self, String> {
    let text = |key: &str| match spec.get(key) {
      None | Some(Value::Null) => Ok(None),
      Some(Value::String(text)) => Ok(Some(text.as_str())),
      Some(_) => Err(format!("{path}.{key}: expected a string")),
    };
    let mut field = match text("selector")? {
      Some(selector) => Self::of_selector(selector, path)?,
      None => Self::default(),
    };
    if let Some(attribute) = text("attribute")? {
      field.read_attribute(attribute);
    }
    if let Some(kind) = text("type")? {
      field.set_type(kind).map_err(|error| format!("{path}.type: {error}"))?;
    }
    field.all = match spec.get("all") {
      None => false,
      Some(all) => all
        .as_bool()
        .ok_or_else(|| format!("{path}.all: expected true or false"))?,
    };
    if let Some(fields) = spec.get("fields") {
      let Value::Object(fields) = fields else {
        return Err(format!("{path}.fields: expected an object"));
      };
      field.read = Read::Fields;
      field.fields = Self::parse_fields(fields, path, depth)?;
    }
    if let Some(regex) = text("regex")? {
      field.regex = Some(Regex::new(regex).map_err(|error| format!("{path}.regex: {error}"))?);
    }
    field.replace = text("replace")?.map(str::to_owned);
    if field.replace.is_some() && field.regex.is_none() {
      return Err(format!("{path}.replace: needs a regex"));
    }
    field.group = match spec.get("group") {
      None => None,
      Some(group) => Some(
        group
          .as_u64()
          .and_then(|group| usize::try_from(group).ok())
          .ok_or_else(|| format!("{path}.group: expected a number"))?,
      ),
    };
    field.default = spec.get("default").cloned();
    field.required = spec.get("required").and_then(Value::as_bool).unwrap_or(false);
    Ok(field)
  }

  fn set_type(&mut self, kind: &str) -> std::result::Result<(), String> {
    match kind {
      "text" | "string" => {},
      "markdown" => self.read = Read::Markdown,
      "html" => self.read = Read::Html,
      "outerHtml" => self.read = Read::OuterHtml,
      "url" => self.read = Read::Url,
      "value" => self.read = Read::Value,
      "count" => self.read = Read::Count,
      "number" => self.convert = Convert::Number,
      "integer" => self.convert = Convert::Integer,
      "json" => self.convert = Convert::Json,
      // Without an attribute to read, whether it is there is the answer.
      "boolean" if self.attribute.is_none() => self.read = Read::Exists,
      "boolean" => self.convert = Convert::Boolean,
      other => return Err(format!("no such type: {other}")),
    }
    Ok(())
  }

  fn of_schema(schema: &Value, path: &str, name: Option<&str>, depth: usize) -> std::result::Result<Self, String> {
    if depth > MAX_DEPTH {
      return Err(format!("{path}: the schema goes deeper than {MAX_DEPTH}"));
    }
    let text = |key: &str| schema.get(key).and_then(Value::as_str);
    let selector = text("selector").or_else(|| text("x-selector"));
    let kind = match schema.get("type") {
      Some(Value::Array(kinds)) => kinds.iter().filter_map(Value::as_str).find(|kind| *kind != "null"),
      kind => kind.and_then(Value::as_str),
    };
    if kind == Some("array") {
      let items = schema.get("items").unwrap_or(&Value::Null);
      let mut item = Self::of_schema(items, &format!("{path}[]"), name, depth + 1)?;
      if let Some(selector) = selector {
        let of_list = Self::of_selector(selector, path)?;
        item.selector = of_list.selector;
        if of_list.attribute.is_some() {
          (item.read, item.attribute) = (of_list.read, of_list.attribute);
        }
        item.named = None;
      }
      item.all = true;
      return Ok(item);
    }
    let mut field = match selector {
      Some(selector) => Self::of_selector(selector, path)?,
      None => Self::default(),
    };
    if let Some(attribute) = text("attribute").or_else(|| text("x-attribute")) {
      field.read_attribute(attribute);
    }
    if let Some(Value::Object(properties)) = schema.get("properties") {
      field.read = Read::Fields;
      field.fields = properties
        .iter()
        .map(|(name, schema)| {
          let property = Self::of_schema(schema, &format!("{path}.{name}"), Some(name), depth + 1)?;
          Ok((name.clone(), property))
        })
        .collect::<std::result::Result<_, String>>()?;
      return Ok(field);
    }
    if field.read == Read::Text {
      match (kind, text("format")) {
        (Some("boolean"), _) => field.read = Read::Exists,
        (_, Some("uri" | "url")) => field.read = Read::Url,
        (_, Some("markdown")) => field.read = Read::Markdown,
        (_, Some("html")) => field.read = Read::Html,
        _ => {},
      }
    }
    match kind {
      Some("number") => field.convert = Convert::Number,
      Some("integer") => field.convert = Convert::Integer,
      Some("boolean") => field.convert = Convert::Boolean,
      _ => {},
    }
    if field.selector.is_none() && field.attribute.is_none() {
      field.named = name.map(str::to_owned);
    }
    Ok(field)
  }

  fn asked(&self) -> Value {
    let fields: Map<String, Value> = self
      .fields
      .iter()
      .filter(|(_, field)| field.named.is_none())
      .map(|(name, field)| (name.clone(), field.asked()))
      .collect();
    json!({
      "selector": self.selector,
      "all": self.all,
      "read": self.read,
      "attribute": self.attribute,
      "fields": fields,
    })
  }

  fn any(&self, test: &impl Fn(&Self) -> bool) -> bool {
    test(self) || self.fields.iter().any(|(_, field)| field.any(test))
  }

  fn finish(&self, raw: Value, page: Option<&Said<'_>>, path: &str) -> std::result::Result<Value, String> {
    if self.all {
      let Value::Array(items) = raw else {
        return Ok(Value::Array(Vec::new()));
      };
      return items
        .into_iter()
        .enumerate()
        .map(|(at, item)| self.finish_one(item, None, &format!("{path}[{at}]")))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map(Value::Array);
    }
    self.finish_one(raw, page, path)
  }

  fn finish_one(&self, raw: Value, page: Option<&Said<'_>>, path: &str) -> std::result::Result<Value, String> {
    let value = match raw {
      Value::Object(mut raw) if self.read == Read::Fields => {
        let mut out = Map::new();
        for (name, field) in &self.fields {
          let path = format!("{path}.{name}");
          let value = match &field.named {
            Some(named) => field.look_up(named, page),
            None => field.finish(raw.remove(name).unwrap_or(Value::Null), page, &path)?,
          };
          out.insert(name.clone(), value);
        }
        Value::Object(out)
      },
      Value::Object(raw) => raw
        .get("captured")
        .and_then(Value::as_str)
        .map_or(Value::Null, |capture| {
          let text = PageText::new(capture.to_owned(), String::new());
          self.convert(if self.read == Read::Markdown {
            text.markdown(RenderOptions::default()).0
          } else {
            text.text_inside()
          })
        }),
      Value::String(text) => self.convert(text),
      other => other,
    };
    if !value.is_null() {
      return Ok(value);
    }
    match &self.default {
      Some(default) => Ok(default.clone()),
      None if self.required => Err(format!(
        "{path}: required, and {}",
        match &self.selector {
          Some(selector) => format!("nothing usable matches '{selector}'"),
          None => "there is nothing usable".to_owned(),
        }
      )),
      None => Ok(Value::Null),
    }
  }

  fn convert(&self, text: String) -> Value {
    let text = match (&self.regex, &self.replace) {
      (Some(regex), Some(replace)) => regex.replace_all(&text, replace.as_str()).into_owned(),
      (Some(regex), None) => {
        // The first group is what a pattern with one is for.
        let group = self.group.unwrap_or_else(|| usize::from(regex.captures_len() > 1));
        match regex.captures(&text).and_then(|captures| captures.get(group)) {
          Some(found) => found.as_str().to_owned(),
          None => return Value::Null,
        }
      },
      _ => text,
    };
    match self.convert {
      Convert::None => Value::String(text),
      Convert::Number => number_in(&text)
        .and_then(serde_json::Number::from_f64)
        .map_or(Value::Null, Value::Number),
      Convert::Integer => number_in(&text).map_or(Value::Null, |number| {
        #[expect(
          clippy::cast_possible_truncation,
          reason = "a float cast saturates, and the fraction is what goes"
        )]
        let whole = number.trunc() as i64;
        whole.into()
      }),
      Convert::Boolean => match text.trim().to_ascii_lowercase().as_str() {
        "" | "false" | "no" | "0" | "off" => false.into(),
        _ => true.into(),
      },
      Convert::Json => serde_json::from_str(&text).unwrap_or(Value::Null),
    }
  }

  /// A property without a selector, from what the page says about itself.
  fn look_up(&self, name: &str, page: Option<&Said<'_>>) -> Value {
    let found = page.and_then(|page| page.look_up(name)).unwrap_or(Value::Null);
    match found {
      Value::String(text) if !self.all => self.convert(text),
      Value::Array(items) if !self.all => match items.into_iter().next() {
        Some(Value::String(text)) => self.convert(text),
        first => first.unwrap_or(Value::Null),
      },
      Value::Null if self.all => Value::Array(Vec::new()),
      Value::Array(items) => Value::Array(items),
      one if self.all => Value::Array(vec![one]),
      Value::Number(number) if self.convert == Convert::None => Value::String(number.to_string()),
      other => other,
    }
  }
}

fn describes(object: &Map<String, Value>) -> bool {
  const TYPES: &[&str] = &[
    "text",
    "string",
    "markdown",
    "html",
    "outerHtml",
    "url",
    "value",
    "count",
    "number",
    "integer",
    "json",
    "boolean",
  ];
  let typed = object
    .get("type")
    .and_then(Value::as_str)
    .is_some_and(|kind| TYPES.contains(&kind));
  object.keys().all(|key| DESCRIBES.contains(&key.as_str()))
    && (typed
      || ["selector", "fields", "attribute"]
        .iter()
        .any(|key| object.contains_key(*key)))
}

/// `a.more@href` is the `href` of `a.more`. An `@` in brackets or quotes is the
/// selector's own.
fn split_attribute(selector: &str) -> (&str, Option<&str>) {
  let selector = selector.trim();
  match selector.rsplit_once('@') {
    Some((before, attribute))
      if !attribute.is_empty()
        && attribute
          .chars()
          .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':')) =>
    {
      (before.trim(), Some(attribute))
    },
    _ => (selector, None),
  }
}

/// The first number in `text`, written in any of the usual ways: `$1,019.99`,
/// `1.019,99 €`, `1 019,99`, `-3`.
fn number_in(text: &str) -> Option<f64> {
  let (before, number) = text.split_at_checked(text.find(|c: char| c.is_ascii_digit())?)?;
  let before = before.trim_end();
  let negative = before.ends_with(['-', '\u{2212}'])
    || before
      .trim_end_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '\u{2212}')
      .ends_with(['-', '\u{2212}'])
      && !before.contains(char::is_alphanumeric);
  let mut digits = String::new();
  let mut rest = number.chars().peekable();
  while let Some(c) = rest.next() {
    let next_is_digit = rest.peek().is_some_and(char::is_ascii_digit);
    match c {
      '0'..='9' => digits.push(c),
      '.' | ',' if next_is_digit => digits.push(c),
      '\'' | '\u{2019}' if next_is_digit => digits.push('_'),
      // A space groups digits only by three.
      ' ' | '\u{a0}' | '\u{202f}' if groups_three(rest.clone()) => digits.push('_'),
      _ => break,
    }
  }
  let digits = digits.replace('_', "");
  let (last_dot, last_comma) = (digits.rfind('.'), digits.rfind(','));
  let decimal = match (last_dot, last_comma) {
    (Some(dot), Some(comma)) => Some(dot.max(comma)),
    (Some(dot), None) => (digits.matches('.').count() == 1).then_some(dot),
    // One comma before three digits groups thousands.
    (None, Some(comma)) => (digits.matches(',').count() == 1 && digits.len() - comma != 4).then_some(comma),
    (None, None) => None,
  };
  let plain: String = digits
    .char_indices()
    .filter_map(|(at, c)| match c {
      '.' | ',' => (Some(at) == decimal).then_some('.'),
      c => Some(c),
    })
    .collect();
  let number: f64 = plain.parse().ok()?;
  Some(if negative { -number } else { number })
}

fn groups_three(rest: impl Iterator<Item = char>) -> bool {
  let mut rest = rest;
  let three = rest.by_ref().take(3).filter(char::is_ascii_digit).count() == 3;
  three && !rest.next().is_some_and(|c| c.is_ascii_digit())
}

/// What a page says about itself, for properties without a selector.
struct Said<'p> {
  metadata: &'p Metadata,
  tables: &'p [ExtractedTable],
}

impl Said<'_> {
  fn look_up(&self, name: &str) -> Option<Value> {
    let wanted = key(name);
    let known = match wanted.as_str() {
      "description" | "summary" => self.metadata.description.clone(),
      "author" => self.metadata.author.clone(),
      "published" | "date" | "datepublished" => self.metadata.published.clone(),
      "sitename" => self.metadata.site_name.clone(),
      "language" | "lang" => self.metadata.lang.clone(),
      _ => None,
    };
    self
      .metadata
      .json_ld
      .iter()
      .chain(&self.metadata.microdata)
      .find_map(|item| in_item(item, &wanted, 0))
      .or_else(|| known.map(Value::String))
      .or_else(|| self.in_meta(&wanted))
      .or_else(|| self.in_tables(&wanted))
  }

  fn in_meta(&self, wanted: &str) -> Option<Value> {
    self
      .metadata
      .open_graph
      .iter()
      .chain(&self.metadata.meta)
      .find(|(name, _)| {
        let name = name.rsplit([':', '.']).next().unwrap_or(name);
        key(name) == wanted
      })
      .map(|(_, value)| Value::String(value.clone()))
  }

  /// A table of two columns names a value in each row.
  fn in_tables(&self, wanted: &str) -> Option<Value> {
    self
      .tables
      .iter()
      .flat_map(|table| std::iter::once(&table.headers).chain(&table.rows))
      .find_map(|row| match row.as_slice() {
        [name, value] if key(name) == wanted => Some(Value::String(value.clone())),
        _ => None,
      })
  }
}

fn in_item(item: &Value, wanted: &str, depth: usize) -> Option<Value> {
  if depth > 6 {
    return None;
  }
  match item {
    Value::Object(object) => {
      let direct = object
        .iter()
        .find(|(name, _)| !name.starts_with('@') && key(name) == wanted)
        .map(|(_, value)| match value {
          // `{ "@type": "Brand", "name": "Acme" }` is the brand Acme.
          Value::Object(thing) => thing
            .get("name")
            .or_else(|| thing.get("@value"))
            .unwrap_or(value)
            .clone(),
          value => value.clone(),
        });
      direct.or_else(|| {
        ["properties", "@graph", "mainEntity", "offers"]
          .iter()
          .find_map(|inner| in_item(object.get(*inner)?, wanted, depth + 1))
      })
    },
    Value::Array(items) => items.iter().find_map(|item| in_item(item, wanted, depth + 1)),
    _ => None,
  }
}

/// `datePublished`, `date_published` and `Date published` are one name.
fn key(name: &str) -> String {
  name
    .chars()
    .filter(|c| c.is_alphanumeric())
    .flat_map(char::to_lowercase)
    .collect()
}

impl ExtractSpec {
  /// The spec as it was given.
  #[must_use]
  pub fn as_written(&self) -> &Value {
    &self.written
  }

  /// # Errors
  /// Returns an error if the spec does not read.
  pub(super) fn check(&self) -> Result<()> {
    self.field().map(|_| ())
  }

  fn field(&self) -> Result<&Field> {
    self
      .parsed
      .as_ref()
      .map_err(|reason| FerriError::invalid_argument("spec", reason.clone()))
  }

  /// What the page's script is asked.
  pub(super) fn asked(&self) -> Value {
    self.parsed.as_ref().map_or(Value::Null, Field::asked)
  }

  pub(super) fn reads_what_the_page_says(&self) -> bool {
    self
      .parsed
      .as_ref()
      .is_ok_and(|field| field.any(&|field| field.named.is_some()))
  }

  /// The answer of the page's script as what was asked for.
  pub(super) fn finish(&self, raw: Value, page: Option<(&Metadata, &[ExtractedTable])>) -> Result<Value> {
    let page = page.map(|(metadata, tables)| Said { metadata, tables });
    let mut data = self
      .field()?
      .finish(raw, page.as_ref(), "$")
      .map_err(|reason| FerriError::invalid_argument("extract", reason))?;
    if let Some(schema) = &self.schema {
      drop_nulls(&mut data);
      let errors = validate_json_schema(&data, schema);
      if !errors.is_empty() {
        let reason = format!("the page does not satisfy the schema: {}", errors.join("; "));
        return Err(FerriError::invalid_argument("schema", reason));
      }
    }
    Ok(data)
  }
}

/// A property that is not there is missing, to a schema, rather than null.
fn drop_nulls(value: &mut Value) {
  match value {
    Value::Object(object) => {
      object.retain(|_, value| !value.is_null());
      object.values_mut().for_each(drop_nulls);
    },
    Value::Array(items) => items.iter_mut().for_each(drop_nulls),
    _ => {},
  }
}

/// Validate a JSON `value` against a lightweight structural JSON Schema.
///
/// Supports:
/// - `type`: `"string"`, `"number"`, `"integer"`, `"boolean"`, `"array"`,
///   `"object"`, `"null"`, or an array of allowed type names
/// - `required`: required property keys on JSON objects
/// - `properties`: recursive schema validation for present object properties
/// - `items`: recursive schema validation for JSON array elements
/// - `enum`: allowed literal values
/// - `minLength` / `maxLength`, `minItems` / `maxItems`, `minimum` / `maximum`
///
/// Returns a list of human-readable error strings (empty when valid).
#[must_use]
pub fn validate_json_schema(value: &serde_json::Value, schema: &serde_json::Value) -> Vec<String> {
  let mut errors = Vec::new();
  validate_node(value, schema, "$", &mut errors);
  errors
}

fn json_value_matches_type(value: &serde_json::Value, expected: &str) -> bool {
  match expected {
    "string" => value.is_string(),
    "number" => value.is_number(),
    "integer" => {
      value.as_i64().is_some()
        || value.as_u64().is_some()
        || value.as_f64().is_some_and(|f| f.is_finite() && f.fract() == 0.0)
    },
    "boolean" => value.is_boolean(),
    "array" => value.is_array(),
    "object" => value.is_object(),
    "null" => value.is_null(),
    _ => true,
  }
}

fn json_type_name(value: &serde_json::Value) -> &'static str {
  match value {
    serde_json::Value::Null => "null",
    serde_json::Value::Bool(_) => "boolean",
    serde_json::Value::Number(n) => {
      if n.is_i64() || n.is_u64() {
        "integer"
      } else {
        "number"
      }
    },
    serde_json::Value::String(_) => "string",
    serde_json::Value::Array(_) => "array",
    serde_json::Value::Object(_) => "object",
  }
}

fn validate_node(value: &serde_json::Value, schema: &serde_json::Value, path: &str, errors: &mut Vec<String>) {
  let Some(schema_obj) = schema.as_object() else {
    return;
  };

  if let Some(type_spec) = schema_obj.get("type") {
    let type_ok = match type_spec {
      serde_json::Value::String(expected) => json_value_matches_type(value, expected),
      serde_json::Value::Array(allowed) => allowed
        .iter()
        .filter_map(serde_json::Value::as_str)
        .any(|expected| json_value_matches_type(value, expected)),
      _ => true,
    };
    if !type_ok {
      errors.push(format!(
        "{path}: expected type {type_spec}, got {}",
        json_type_name(value)
      ));
      return;
    }
  }

  if let Some(allowed) = schema_obj.get("enum").and_then(serde_json::Value::as_array)
    && !allowed.iter().any(|candidate| candidate == value)
  {
    errors.push(format!("{path}: value is not one of the allowed enum values"));
  }

  match value {
    serde_json::Value::String(s) => {
      let char_len = s.chars().count();
      if let Some(min_len) = schema_obj.get("minLength").and_then(serde_json::Value::as_u64)
        && (char_len as u64) < min_len
      {
        errors.push(format!(
          "{path}: string length {char_len} is less than minLength {min_len}"
        ));
      }
      if let Some(max_len) = schema_obj.get("maxLength").and_then(serde_json::Value::as_u64)
        && (char_len as u64) > max_len
      {
        errors.push(format!("{path}: string length {char_len} exceeds maxLength {max_len}"));
      }
    },
    serde_json::Value::Number(n) => {
      if let Some(num) = n.as_f64() {
        if let Some(min) = schema_obj.get("minimum").and_then(serde_json::Value::as_f64)
          && num < min
        {
          errors.push(format!("{path}: number {num} is less than minimum {min}"));
        }
        if let Some(max) = schema_obj.get("maximum").and_then(serde_json::Value::as_f64)
          && num > max
        {
          errors.push(format!("{path}: number {num} exceeds maximum {max}"));
        }
      }
    },
    serde_json::Value::Array(items) => {
      if let Some(min_items) = schema_obj.get("minItems").and_then(serde_json::Value::as_u64)
        && (items.len() as u64) < min_items
      {
        errors.push(format!(
          "{path}: array length {} is less than minItems {min_items}",
          items.len()
        ));
      }
      if let Some(max_items) = schema_obj.get("maxItems").and_then(serde_json::Value::as_u64)
        && (items.len() as u64) > max_items
      {
        errors.push(format!(
          "{path}: array length {} exceeds maxItems {max_items}",
          items.len()
        ));
      }
      if let Some(item_schema) = schema_obj.get("items") {
        for (idx, item) in items.iter().enumerate() {
          let item_path = format!("{path}[{idx}]");
          validate_node(item, item_schema, &item_path, errors);
        }
      }
    },
    serde_json::Value::Object(map) => {
      if let Some(required) = schema_obj.get("required").and_then(serde_json::Value::as_array) {
        for key in required.iter().filter_map(serde_json::Value::as_str) {
          if !map.contains_key(key) {
            errors.push(format!("{path}: missing required property '{key}'"));
          }
        }
      }
      if let Some(properties) = schema_obj.get("properties").and_then(serde_json::Value::as_object) {
        for (prop_name, prop_schema) in properties {
          if let Some(prop_val) = map.get(prop_name) {
            let prop_path = format!("{path}.{prop_name}");
            validate_node(prop_val, prop_schema, &prop_path, errors);
          }
        }
      }
    },
    _ => {},
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn field(spec: Value) -> Field {
    ExtractSpec::from(spec).parsed.unwrap()
  }

  #[test]
  fn a_spec_reads_in_its_short_and_its_long_form() {
    let spec = field(json!({
      "title": "h1",
      "link": "a.more@href",
      "id": "@data-id",
      "tags": [".tag"],
      "products": [{ "selector": ".card", "fields": { "name": "h3" } }],
      "price": { "selector": ".price", "type": "number" },
      "maker": { "name": ".maker", "city": ".city" }
    }));
    let named = |name: &str| &spec.fields.iter().find(|(field, _)| field == name).unwrap().1;
    assert_eq!(named("title").selector.as_deref(), Some("h1"));
    assert_eq!(
      (named("link").read, named("link").selector.as_deref()),
      (Read::Url, Some("a.more"))
    );
    assert_eq!(
      (named("id").read, named("id").selector.as_deref()),
      (Read::Attribute, None)
    );
    assert!(named("tags").all);
    assert!(named("products").all && named("products").read == Read::Fields);
    assert_eq!(named("price").convert, Convert::Number);
    assert_eq!(named("maker").fields.len(), 2);
  }

  #[test]
  fn a_spec_that_does_not_read_says_where() {
    for (spec, expected) in [
      (json!({ "a": 1 }), "$.a: a field is"),
      (
        json!({ "a": { "selector": ".x", "type": "colour" } }),
        "$.a.type: no such type: colour",
      ),
      (json!({ "a": { "selector": ".x", "regex": "(" } }), "$.a.regex:"),
      (json!({ "a": ["b", "c"] }), "$.a: a list holds"),
      (json!({ "a": "" }), "$.a: the selector is empty"),
    ] {
      let error = ExtractSpec::from(spec).check().unwrap_err().to_string();
      assert!(error.contains(expected), "{error}");
    }
  }

  #[test]
  fn numbers_are_read_as_people_write_them() {
    for (text, expected) in [
      ("$1,019.99", 1019.99),
      ("1.019,99 €", 1019.99),
      ("1 019,99 kr", 1019.99),
      ("CHF 1'019.50", 1019.5),
      ("1,000", 1000.0),
      ("1,234,567", 1_234_567.0),
      ("3,5 stars", 3.5),
      ("4.5 out of 5", 4.5),
      ("-3 °C", -3.0),
      ("- $12.50", -12.5),
      ("pages 10-20", 10.0),
      ("12 34", 12.0),
    ] {
      assert_eq!(number_in(text), Some(expected), "{text}");
    }
    assert_eq!(number_in("none"), None);
  }

  #[test]
  fn values_are_picked_replaced_converted_and_defaulted() {
    let raw = json!({ "unit": "$4 per box", "clean": "a-b-c", "count": "7 left", "gone": null, "flag": "false" });
    let spec = ExtractSpec::from(json!({
      "unit": { "selector": "u", "regex": "per (.+)" },
      "clean": { "selector": "c", "regex": "-", "replace": "" },
      "count": { "selector": "n", "type": "integer" },
      "gone": { "selector": "g", "default": "none" },
      "flag": { "attribute": "data-on", "type": "boolean" }
    }));
    let data = spec.finish(raw, None).unwrap();
    assert_eq!(
      data,
      json!({ "unit": "box", "clean": "abc", "count": 7, "gone": "none", "flag": false })
    );
  }

  #[test]
  fn what_is_required_and_missing_is_an_error_that_names_it() {
    let spec = ExtractSpec::from(json!({ "price": { "selector": ".price", "type": "number", "required": true } }));
    let error = spec.finish(json!({ "price": null }), None).unwrap_err().to_string();
    assert!(
      error.contains("$.price: required, and nothing usable matches '.price'"),
      "{error}"
    );
  }

  #[test]
  fn a_schema_takes_from_the_page_itself_what_has_no_selector() {
    let schema = json!({
      "type": "object",
      "required": ["name", "price"],
      "properties": {
        "name": { "type": "string" },
        "price": { "type": "number" },
        "brand": { "type": "string" },
        "weight": { "type": "string" },
        "tags": { "type": "array", "selector": ".tag", "items": { "type": "string" } },
        "missing": { "type": "string" }
      }
    });
    let spec = ExtractSpec::from(schema);
    assert!(spec.reads_what_the_page_says());
    let metadata = Metadata {
      json_ld: vec![json!({
        "@type": "Product", "name": "Kettle", "brand": { "@type": "Brand", "name": "Acme" },
        "offers": { "price": "39.00" }
      })],
      ..Metadata::default()
    };
    let tables = [ExtractedTable {
      rows: vec![vec!["Weight".into(), "1.2 kg".into()]],
      ..ExtractedTable::default()
    }];
    let raw = json!({ "tags": ["a", "b"] });
    let data = spec.finish(raw, Some((&metadata, &tables))).unwrap();
    assert_eq!(
      data,
      json!({ "name": "Kettle", "price": 39.0, "brand": "Acme", "weight": "1.2 kg", "tags": ["a", "b"] })
    );
    let error = spec.finish(json!({}), None).unwrap_err().to_string();
    assert!(error.contains("missing required property 'name'"), "{error}");
  }

  #[test]
  fn validate_json_schema_checks_required_keys_and_all_primitive_and_composite_types() {
    let schema = json!({
      "type": "object",
      "required": ["name", "price", "stock", "active", "tags", "meta"],
      "properties": {
        "name": { "type": "string", "minLength": 2 },
        "price": { "type": "number", "minimum": 0 },
        "stock": { "type": "integer", "minimum": 0 },
        "active": { "type": "boolean" },
        "tags": { "type": "array", "minItems": 1, "items": { "type": "string" } },
        "meta": {
          "type": "object",
          "required": ["sku"],
          "properties": { "sku": { "type": "string" } }
        }
      }
    });

    let valid = json!({
      "name": "Widget",
      "price": 19.99,
      "stock": 5,
      "active": true,
      "tags": ["sale"],
      "meta": { "sku": "W-01" }
    });
    assert_eq!(validate_json_schema(&valid, &schema), [] as [String; 0]);

    let invalid = json!({
      "name": "A",
      "price": "not-a-number",
      "stock": 3.5,
      "active": "yes",
      "tags": [123],
      "meta": {}
    });
    let errors = validate_json_schema(&invalid, &schema);
    assert!(errors.iter().any(|e| e.contains("$.name")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("$.price")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("$.stock")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("$.active")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("$.tags[0]")), "{errors:?}");
    assert!(
      errors.iter().any(|e| e.contains("missing required property 'sku'")),
      "{errors:?}"
    );
  }
}
