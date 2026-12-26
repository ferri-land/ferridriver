//! The configuration of `cucumber-js`, read as ours.
//!
//! `cucumber.js`, `cucumber.json` and `cucumber.yaml` hold profiles: `default`
//! and those `--profile` asks for. A profile there replaces the default one,
//! where ours is laid over it, so each says all that any of them says.

use std::path::Path;

use serde_json::{Map, Value, json};

/// The options of `cucumber-js` that say how it loads code or ends, which are
/// nothing to say here.
const WITHOUT_MEANING: &[&str] = &["backtrace", "forceExit", "loader", "requireModule", "workerOptions"];

/// Those that ask for something there is not.
const UNSUPPORTED: &[&str] = &["publish", "plugin", "pluginOptions"];

const KNOWN: &[&str] = &[
  "paths",
  "dryRun",
  "failFast",
  "format",
  "formatOptions",
  "import",
  "language",
  "name",
  "order",
  "parallel",
  "require",
  "retry",
  "retryTagFilter",
  "shard",
  "strict",
  "tags",
  "worldParameters",
];

/// Whether `path` is one of the files `cucumber-js` looks for.
#[must_use]
pub fn is_cucumber_config(path: &Path) -> bool {
  path.file_stem().is_some_and(|stem| stem == "cucumber")
}

fn is_option(key: &str) -> bool {
  [KNOWN, WITHOUT_MEANING, UNSUPPORTED]
    .iter()
    .any(|keys| keys.contains(&key))
}

/// Our document for `exported`, the contents of such a file: its profiles, or
/// the default one alone.
///
/// # Errors
///
/// When a profile has an option `cucumber-js` does not have, or one of another
/// kind of value than it takes.
pub fn document(exported: &Value) -> anyhow::Result<Value> {
  let Some(exported) = exported.as_object() else {
    anyhow::bail!("a cucumber configuration is an object with a profile for each name");
  };
  let alone = Map::from_iter([("default".to_string(), Value::Object(exported.clone()))]);
  let profiles = if exported.keys().any(|key| is_option(key)) {
    &alone
  } else {
    exported
  };
  let mut mapped: Vec<(&String, Map<String, Value>)> = Vec::new();
  for (name, profile) in profiles {
    let profile = section(profile).map_err(|e| anyhow::anyhow!("profile \"{name}\": {e}"))?;
    mapped.push((name, profile));
  }
  let defaults = section(&json!({}))?;
  let bdd_of = |section: &Map<String, Value>| {
    section
      .get("bdd")
      .and_then(Value::as_object)
      .cloned()
      .unwrap_or_default()
  };
  let keys: Vec<String> = mapped.iter().flat_map(|(_, profile)| profile.keys().cloned()).collect();
  let bdd_keys: Vec<String> = mapped
    .iter()
    .flat_map(|(_, profile)| bdd_of(profile).into_iter().map(|(key, _)| key))
    .collect();
  for (_, profile) in &mut mapped {
    let mut bdd = bdd_of(profile);
    for key in &bdd_keys {
      bdd.entry(key.clone()).or_insert_with(|| match key.as_str() {
        "dryRun" => json!(false),
        "strict" => json!(true),
        key => bdd_of(&defaults).get(key).cloned().unwrap_or(Value::Null),
      });
    }
    profile.insert("bdd".into(), Value::Object(bdd));
    for key in &keys {
      profile.entry(key.clone()).or_insert_with(|| match key.as_str() {
        "retries" | "maxFailures" => json!(0),
        "shuffle" => json!(false),
        key => defaults.get(key).cloned().unwrap_or(Value::Null),
      });
    }
  }
  let mut test = defaults;
  let mut named = Map::new();
  for (name, profile) in mapped {
    if name == "default" {
      test.extend(profile);
    } else {
      named.insert(name.clone(), Value::Object(profile));
    }
  }
  test.insert("profiles".into(), Value::Object(named));
  Ok(json!({ "test": test }))
}

/// The `[test]` section for one profile.
fn section(profile: &Value) -> anyhow::Result<Map<String, Value>> {
  let from_line;
  let options = match profile {
    Value::Object(options) => options,
    Value::String(line) => {
      from_line = command_line(&words(line))?;
      &from_line
    },
    Value::Array(line) => {
      let line: Vec<String> = line.iter().filter_map(Value::as_str).map(str::to_string).collect();
      from_line = command_line(&line)?;
      &from_line
    },
    _ => anyhow::bail!("expected an object of options"),
  };
  if let Some(unknown) = options.keys().find(|key| !is_option(key)) {
    anyhow::bail!("cucumber-js has no option \"{unknown}\"");
  }
  for key in UNSUPPORTED.iter().filter(|key| options.get(**key).is_some_and(is_set)) {
    tracing::warn!("`{key}` of the cucumber configuration does nothing here");
  }

  let mut test = Map::new();
  let mut bdd = Map::new();
  let texts = |key: &str| texts(options.get(key));
  let paths = texts("paths")?;
  let steps = [texts("import")?, texts("require")?].concat();
  test.insert(
    "testMatch".into(),
    or_default(&paths, &["features/**/*.feature", "features/**/*.feature.md"]),
  );
  bdd.insert(
    "steps".into(),
    or_default(&steps, &["features/**/*.{js,cjs,mjs,ts,cts,mts}"]),
  );
  bdd.insert("builtinSteps".into(), json!(false));
  // There, a step has five seconds and a scenario has no limit.
  test.insert("timeout".into(), json!(0));
  bdd.insert("stepTimeout".into(), json!(5000));
  let parallel = options.get("parallel").and_then(Value::as_u64).unwrap_or(0);
  test.insert("workers".into(), json!(parallel.max(1)));
  test.insert("fullyParallel".into(), json!(parallel > 0));

  let tags = texts("tags")?;
  if !tags.is_empty() {
    bdd.insert("tags".into(), json!(all_of(&tags)));
  }
  let names = texts("name")?;
  if !names.is_empty() {
    test.insert("grep".into(), json!(names.join("|")));
  }
  for key in ["dryRun", "language", "strict", "worldParameters"] {
    if let Some(value) = options.get(key) {
      bdd.insert(key.into(), value.clone());
    }
  }
  let retried = texts("retryTagFilter")?;
  if !retried.is_empty() {
    bdd.insert("retryTags".into(), json!(all_of(&retried)));
  }
  if let Some(retries) = options.get("retry") {
    test.insert("retries".into(), retries.clone());
  }
  if let Some(stops) = options.get("failFast").and_then(Value::as_bool) {
    test.insert("maxFailures".into(), json!(u8::from(stops)));
  }
  match options.get("order").and_then(Value::as_str).unwrap_or("defined") {
    "defined" => {},
    "reverse" => _ = bdd.insert("order".into(), json!("reverse")),
    "random" => _ = test.insert("shuffle".into(), json!(true)),
    order => match order.strip_prefix("random:") {
      Some(seed) => _ = test.insert("shuffle".into(), json!(seed)),
      None => anyhow::bail!("there is no order \"{order}\" here: `defined`, `reverse`, `random` and `random:SEED` are"),
    },
  }
  if let Some(shard) = options.get("shard").and_then(Value::as_str) {
    let (current, total) = shard.split_once('/').unwrap_or((shard, "1"));
    test.insert(
      "shard".into(),
      json!({ "current": current.parse::<u32>()?, "total": total.parse::<u32>()? }),
    );
  }
  test.insert("bdd".into(), Value::Object(bdd));
  test.insert("reporter".into(), reporters(options)?);
  Ok(test)
}

/// One tag expression for what all of `expressions` are for.
fn all_of(expressions: &[String]) -> String {
  match expressions {
    [one] => one.clone(),
    several => {
      let several: Vec<String> = several.iter().map(|one| format!("( {one} )")).collect();
      several.join(" and ")
    },
  }
}

fn is_set(value: &Value) -> bool {
  !matches!(value, Value::Null | Value::Bool(false)) && value.as_array().is_none_or(|items| !items.is_empty())
}

/// The reporters for `format`, each with its `formatOptions`.
fn reporters(options: &Map<String, Value>) -> anyhow::Result<Value> {
  let formats = match options.get("format") {
    Some(Value::Array(formats)) => formats.clone(),
    Some(Value::String(one)) => vec![json!(one)],
    _ => Vec::new(),
  };
  let given = options.get("formatOptions").and_then(Value::as_object);
  let mut reporters = Vec::new();
  let mut on_terminal = false;
  for format in &formats {
    let (name, target) = match format {
      Value::String(format) => split_format(format),
      Value::Array(pair) => {
        let text = |at: usize| pair.get(at).and_then(Value::as_str).map(str::to_string);
        (text(0).unwrap_or_default(), text(1))
      },
      _ => anyhow::bail!("a format is a name, and the file it is written to"),
    };
    let Some((ours, mut settings)) = reporter(&name) else {
      continue;
    };
    if let Some(extra) = given.and_then(|given| given.get(&name)).and_then(Value::as_object) {
      settings.extend(extra.clone());
    }
    if let Some(target) = &target {
      settings.insert("outputFile".into(), json!(target));
    }
    on_terminal |= target.is_none();
    reporters.push(json!([ours, settings]));
  }
  if !on_terminal {
    reporters.insert(0, json!(["dot", {}]));
  }
  Ok(Value::Array(reporters))
}

/// What reports as the formatter `name` does. `None` for one whose output is
/// part of every report.
fn reporter(name: &str) -> Option<(&str, Map<String, Value>)> {
  let ours = match name {
    "progress" => "dot",
    "progress-bar" => "progress",
    "summary" => "failures",
    "pretty" | "@cucumber/pretty-formatter" => "list",
    "json" => "cucumber-json",
    "message" => "messages",
    "html" => "cucumber-html",
    "usage-json" => "usage",
    "snippets" => return None,
    other => other,
  };
  let mut settings = Map::new();
  if name == "usage-json" {
    settings.insert("format".into(), json!("json"));
  }
  Some((ours, settings))
}

/// `html:report.html` and `"html":"C:\report.html"`.
fn split_format(format: &str) -> (String, Option<String>) {
  let unquoted = |text: &str| text.trim_matches('"').to_string();
  let from = usize::from(format.starts_with('"')) + format.trim_start_matches('"').find('"').unwrap_or(0);
  let colon = format
    .char_indices()
    // A drive, as in `C:\`, is part of a path.
    .find(|(at, c)| *c == ':' && *at >= from && *at > 1);
  match colon.and_then(|(at, _)| Some((format.get(..at)?, format.get(at + 1..)?))) {
    Some((name, target)) => (unquoted(name), Some(unquoted(target))),
    None => (unquoted(format), None),
  }
}

fn or_default(given: &[String], default: &[&str]) -> Value {
  if given.is_empty() { json!(default) } else { json!(given) }
}

/// An option that is a text or a list of them.
fn texts(value: Option<&Value>) -> anyhow::Result<Vec<String>> {
  match value {
    None | Some(Value::Null) => Ok(Vec::new()),
    Some(Value::String(one)) => Ok(vec![one.clone()]),
    Some(Value::Array(several)) => several
      .iter()
      .map(|one| {
        one
          .as_str()
          .map(str::to_string)
          .ok_or_else(|| anyhow::anyhow!("{one} is not a text"))
      })
      .collect(),
    Some(other) => anyhow::bail!("{other} is neither a text nor a list of them"),
  }
}

/// The words of a command line, with those in quotes whole.
fn words(line: &str) -> Vec<String> {
  let mut words = Vec::new();
  let mut word: Option<String> = None;
  let mut quote = None;
  for c in line.chars() {
    match quote {
      Some(open) if c == open => quote = None,
      None if c == '"' || c == '\'' => {
        quote = Some(c);
        word.get_or_insert_default();
      },
      None if c.is_whitespace() => words.extend(word.take()),
      _ => word.get_or_insert_default().push(c),
    }
  }
  words.extend(word);
  words
}

/// The options a command line of `cucumber-js` sets.
fn command_line(line: &[String]) -> anyhow::Result<Map<String, Value>> {
  let mut options = Map::new();
  let mut push = |key: &str, value: String| {
    let list = options.entry(key).or_insert_with(|| json!([]));
    if let Some(list) = list.as_array_mut() {
      list.push(json!(value));
    }
  };
  let mut single: Vec<(&str, Value)> = Vec::new();
  let mut line = line.iter();
  while let Some(word) = line.next() {
    let (flag, attached) = match word.split_once('=') {
      Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
      _ => (word.as_str(), None),
    };
    let mut value = || {
      let value = attached.clone().or_else(|| line.next().cloned());
      value.ok_or_else(|| anyhow::anyhow!("{flag} takes a value"))
    };
    match flag {
      "--tags" | "-t" => push("tags", value()?),
      "--format" | "-f" => push("format", value()?),
      "--import" | "-i" => push("import", value()?),
      "--require" | "-r" => push("require", value()?),
      "--name" => push("name", value()?),
      "--require-module" => push("requireModule", value()?),
      "--loader" | "-l" => push("loader", value()?),
      "--plugin" => push("plugin", value()?),
      "--retry-tag-filter" => push("retryTagFilter", value()?),
      "--language" => single.push(("language", json!(value()?))),
      "--order" => single.push(("order", json!(value()?))),
      "--shard" => single.push(("shard", json!(value()?))),
      "--parallel" => single.push(("parallel", json!(value()?.parse::<u64>()?))),
      "--retry" => single.push(("retry", json!(value()?.parse::<u64>()?))),
      "--world-parameters" => single.push(("worldParameters", serde_json::from_str(&value()?)?)),
      "--format-options" => single.push(("formatOptions", serde_json::from_str(&value()?)?)),
      "--plugin-options" => single.push(("pluginOptions", serde_json::from_str(&value()?)?)),
      "--dry-run" | "-d" => single.push(("dryRun", json!(true))),
      "--fail-fast" => single.push(("failFast", json!(true))),
      "--strict" => single.push(("strict", json!(true))),
      "--no-strict" => single.push(("strict", json!(false))),
      "--publish" => single.push(("publish", json!(true))),
      "--backtrace" | "-b" => single.push(("backtrace", json!(true))),
      "--exit" | "--force-exit" => single.push(("forceExit", json!(true))),
      flag if flag.starts_with('-') => anyhow::bail!("cucumber-js has no option {flag}"),
      path => push("paths", path.to_string()),
    }
  }
  options.extend(single.into_iter().map(|(key, value)| (key.to_string(), value)));
  Ok(options)
}

#[cfg(test)]
mod tests {
  use super::*;

  fn test_of(exported: &Value) -> Value {
    document(exported).expect("a configuration")["test"].clone()
  }

  #[test]
  fn a_default_profile_becomes_the_test_section() {
    let test = test_of(&json!({
      "paths": ["specs/**/*.feature"],
      "import": ["steps/*.js"],
      "require": ["support/*.js"],
      "tags": ["@smoke", "not @wip"],
      "name": ["^a", "b$"],
      "retry": 2,
      "retryTagFilter": "@flaky",
      "parallel": 3,
      "shard": "2/4",
      "format": ["progress-bar", "html:out/r.html", ["json", "r.json"], "\"message\":\"C:\\r.ndjson\"", "snippets"],
      "formatOptions": { "html": { "externalAttachments": true } },
      "worldParameters": { "url": "x" }
    }));
    assert_eq!(test["testMatch"], json!(["specs/**/*.feature"]));
    assert_eq!(test["bdd"]["steps"], json!(["steps/*.js", "support/*.js"]));
    assert_eq!(test["bdd"]["tags"], "( @smoke ) and ( not @wip )");
    assert_eq!(test["grep"], "^a|b$");
    assert_eq!(
      (&test["retries"], &test["bdd"]["retryTags"]),
      (&json!(2), &json!("@flaky"))
    );
    assert_eq!((&test["workers"], &test["fullyParallel"]), (&json!(3), &json!(true)));
    assert_eq!(test["shard"], json!({ "current": 2, "total": 4 }));
    assert_eq!(test["bdd"]["worldParameters"], json!({ "url": "x" }));
    assert_eq!(
      test["reporter"],
      json!([
        ["progress", {}],
        ["cucumber-html", { "externalAttachments": true, "outputFile": "out/r.html" }],
        ["cucumber-json", { "outputFile": "r.json" }],
        ["messages", { "outputFile": "C:\\r.ndjson" }],
      ])
    );
  }

  #[test]
  fn a_profile_replaces_the_default_one() {
    let test = test_of(&json!({
      "default": { "tags": "@smoke", "retry": 1, "format": ["html:r.html"] },
      "ci": "--parallel 2 --format 'json:out dir/r.json' 'specs'",
    }));
    assert_eq!((&test["bdd"]["tags"], &test["retries"]), (&json!("@smoke"), &json!(1)));
    assert_eq!(test["reporter"][0], json!(["dot", {}]), "something is on the terminal");
    let ci = &test["profiles"]["ci"];
    assert_eq!((&ci["bdd"]["tags"], &ci["retries"]), (&Value::Null, &json!(0)));
    assert_eq!((&ci["workers"], &ci["testMatch"]), (&json!(2), &json!(["specs"])));
    assert_eq!(
      ci["reporter"][1],
      json!(["cucumber-json", { "outputFile": "out dir/r.json" }])
    );
  }

  #[test]
  fn an_option_there_is_not_is_refused() {
    let error = document(&json!({ "default": { "path": [] } })).unwrap_err().to_string();
    assert_eq!(error, "profile \"default\": cucumber-js has no option \"path\"");
    let error = document(&json!({ "ci": "--bail" })).unwrap_err().to_string();
    assert_eq!(error, "profile \"ci\": cucumber-js has no option --bail");
  }
}
