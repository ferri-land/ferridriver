//! Evaluating a `--config <file.ts|.js>`.
//!
//! `.ts` / `.js` is a config FORMAT, not a special case: a module layer
//! occupies whatever slot its file occupies, and its default export is a
//! whole configuration document, exactly as a `.toml` file's contents
//! are. The only thing that makes it different is that parsing it needs
//! a bundler and a JavaScript runtime — which is why the config crate
//! calls in here through a loader rather than owning this itself.
//!
//! The module goes through the same rolldown -> bytecode pipeline every
//! other script takes, so a config can `import` helpers, share types
//! with the suite and be written in TypeScript without a build step.
//! Nothing here decides what the document MEANS, which slot it occupies
//! or which keys it may not set.
//!
//! Reached only for a stack that actually HAS a module layer. A
//! configuration written entirely in `.toml` / `.yaml` / `.json` never
//! constructs any of this.

use std::path::Path;
use std::sync::Arc;

use ferrijs::js::Value;

use crate::bundle::{bundle_and_compile_named, eval_bundle_with};
use crate::engine::{RunContext, ScriptCaps, ScriptEngineConfig, Session};
use crate::error::ScriptError;

/// Bundle, evaluate and read the default export of a config module.
///
/// # Errors
///
/// Fails when the module does not bundle, its top level throws, it has
/// no default export, or that export is not an object.
pub async fn evaluate(path: &Path, cwd: &Path, caps: ScriptCaps) -> Result<serde_json::Value, ScriptError> {
  let entry = path.to_path_buf();
  // Its own cache kind: a config module and a spec file with the same
  // path would otherwise share an entry, and they are compiled under
  // different module names.
  let bundle =
    bundle_and_compile_named(std::slice::from_ref(&entry), cwd, &format!("config:{}", path.display())).await?;

  let run_ctx = RunContext {
    vars: Arc::new(crate::vars::InMemoryVars::new()),
    script_root: cwd.to_path_buf(),
    artifacts: None,
    page: None,
    browser_context: None,
    request: None,
    browser: None,
    extensions: crate::Extensions::default(),
    caps,
    session: None,
  };
  let session = Session::create(ScriptEngineConfig::default(), &run_ctx).await?;
  let vm = session.vm_handle();

  let label = path.display().to_string();
  let cucumber = ferridriver_config::layer::cucumber::is_cucumber_config(path);
  let (tx, rx) = std::sync::mpsc::channel();
  eval_bundle_with(&vm, &bundle, move |ctx, namespace| {
    let exported: Value<'_> = if cucumber {
      cucumber_profiles(ctx, &namespace)
    } else {
      namespace.get("default")
    }
    .map_err(|e| ScriptError::internal(format!("config '{label}': reading its default export: {e}")))?;
    if exported.is_undefined() {
      return Err(ScriptError::internal(format!(
        "config '{label}': has no default export — a config module exports its configuration as \
         `export default defineConfig({{ … }})`"
      )));
    }
    let exported = spell_out_regular_expressions(ctx, exported)
      .map_err(|e| ScriptError::internal(format!("config '{label}': reading its default export: {e}")))?;
    let mut document: serde_json::Value = crate::bindings::convert::serde_from_js(ctx, exported)
      .map_err(|e| ScriptError::internal(format!("config '{label}': reading its default export: {e}")))?;
    if !document.is_object() {
      return Err(ScriptError::internal(format!(
        "config '{label}': its default export must be a configuration object"
      )));
    }
    let captured_bdd = read_captured_bdd_configs(ctx);
    if !cucumber {
      normalize_playwright_config(&mut document, &captured_bdd);
    }
    let _ = tx.send(document);
    Ok(())
  })
  .await?;

  rx.try_recv()
    .map_err(|_| ScriptError::internal(format!("config '{}': produced no document", path.display())))
}

/// What `cucumber.js` exports, as `cucumber-js` reads it: a function is asked,
/// the exports of an ES module are a profile each, and `module.exports` has
/// them all.
fn cucumber_profiles<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  namespace: &ferrijs::js::Object<'js>,
) -> ferrijs::js::Result<Value<'js>> {
  let default: Value<'js> = namespace.get("default")?;
  if let Some(profiles) = default.as_function() {
    let profiles: ferrijs::js::MaybePromise<'js> = profiles.call(())?;
    return profiles.finish();
  }
  let has_them_all = default.as_object().is_some_and(|profiles| {
    let own = |name: &str| profiles.contains_key(name).unwrap_or(false);
    own("default")
  });
  if has_them_all {
    return Ok(default);
  }
  let profiles = ferrijs::js::Object::new(ctx.clone())?;
  for name in namespace.keys::<String>() {
    let name = name?;
    let profile: Value<'js> = namespace.get(name.as_str())?;
    profiles.set(name, profile)?;
  }
  if profiles.len() == 1 {
    Ok(default)
  } else {
    Ok(profiles.into_value())
  }
}

/// `testMatch: /log\.spec/i` and its like, as the data a document can hold.
fn spell_out_regular_expressions<'js>(
  ctx: &ferrijs::js::Ctx<'js>,
  value: Value<'js>,
) -> ferrijs::js::Result<Value<'js>> {
  let copy: ferrijs::js::Function<'js> = ctx.eval(
    "(function copy(value) {
      if (value instanceof RegExp) return { regExp: value.source, flags: value.flags };
      if (Array.isArray(value)) return value.map(copy);
      if (value === null || typeof value !== 'object') return value;
      const prototype = Object.getPrototypeOf(value);
      if (prototype !== null && prototype !== Object.prototype) return value;
      return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, copy(item)]));
    })",
  )?;
  copy.call((value,))
}

const FERRIDRIVER_TOP_LEVEL_KEYS: &[&str] = &[
  "test",
  "browser",
  "mcp",
  "session",
  "scripting",
  "bundler",
  "extensions",
  "sidecars",
  "trace",
  "logging",
  "policy",
  "cli",
  "driver",
  "extends",
];

/// Every key of Playwright's `TestConfig` (`packages/playwright/types/test.d.ts`),
/// which `playwright-bdd` adds nothing to.
const PLAYWRIGHT_TOP_LEVEL_KEYS: &[&str] = &[
  "build",
  "captureGitInfo",
  "expect",
  "failOnFlakyTests",
  "forbidOnly",
  "fullyParallel",
  "globalSetup",
  "globalTeardown",
  "globalTimeout",
  "grep",
  "grepInvert",
  "ignoreSnapshots",
  "maxFailures",
  "metadata",
  "name",
  "outputDir",
  "preserveOutput",
  "projects",
  "quiet",
  "repeatEach",
  "reportSlowTests",
  "reporter",
  "respectGitIgnore",
  "retries",
  "retryStrategy",
  "shard",
  "snapshotDir",
  "snapshotPathTemplate",
  "tag",
  "testDir",
  "testIgnore",
  "testMatch",
  "timeout",
  "tsconfig",
  "updateSnapshots",
  "updateSourceMethod",
  "use",
  "webServer",
  "workers",
];

fn read_captured_bdd_configs(ctx: &ferrijs::js::Ctx<'_>) -> Vec<serde_json::Value> {
  let Ok(fd) = ctx.globals().get::<_, ferrijs::js::Object<'_>>("ferridriver") else {
    return Vec::new();
  };
  let Ok(bdd) = fd.get::<_, ferrijs::js::Object<'_>>("bdd") else {
    return Vec::new();
  };
  let Ok(val) = bdd.get::<_, Value<'_>>("__capturedBddConfigs") else {
    return Vec::new();
  };
  if val.is_undefined() || val.is_null() {
    return Vec::new();
  }
  crate::bindings::convert::serde_from_js::<Vec<serde_json::Value>>(ctx, val).unwrap_or_default()
}

/// Detect a flat Playwright / `playwright-bdd` config (`export default defineConfig({ testDir, use, ... })`)
/// and wrap it under `{ "test": ... }`, wiring any `defineBddConfig(...)` / `defineBddProject(...)`
/// calls into `testMatch` and the `steps`, `tags`, `language` and the other keys both have.
fn normalize_playwright_config(document: &mut serde_json::Value, captured_bdd: &[serde_json::Value]) {
  let Some(obj) = document.as_object() else {
    return;
  };
  let has_ferridriver_section = FERRIDRIVER_TOP_LEVEL_KEYS.iter().any(|k| obj.contains_key(*k));
  let has_playwright_key = PLAYWRIGHT_TOP_LEVEL_KEYS.iter().any(|k| obj.contains_key(*k));

  if !has_ferridriver_section && (has_playwright_key || !captured_bdd.is_empty()) {
    let inner = std::mem::replace(document, serde_json::Value::Null);
    let mut wrapper = serde_json::Map::new();
    wrapper.insert("test".to_string(), inner);
    *document = serde_json::Value::Object(wrapper);
  }

  if captured_bdd.is_empty() {
    return;
  }

  let Some(test_obj) = document.get_mut("test").and_then(serde_json::Value::as_object_mut) else {
    return;
  };

  let mut matched_any_project = false;
  if let Some(projects) = test_obj.get_mut("projects").and_then(serde_json::Value::as_array_mut) {
    for project in projects {
      let Some(proj_obj) = project.as_object_mut() else {
        continue;
      };
      let proj_dir = proj_obj.get("testDir").and_then(serde_json::Value::as_str);
      let proj_name = proj_obj.get("name").and_then(serde_json::Value::as_str);
      if let Some(bdd) = captured_bdd.iter().find(|entry| {
        let entry_dir = entry.get("outputDir").and_then(serde_json::Value::as_str);
        let entry_name = entry.get("name").and_then(serde_json::Value::as_str);
        (proj_dir.is_some() && proj_dir == entry_dir) || (proj_name.is_some() && proj_name == entry_name)
      }) {
        apply_bdd_entry(proj_obj, bdd);
        matched_any_project = true;
      }
    }
  }

  let top_dir = test_obj.get("testDir").and_then(serde_json::Value::as_str);
  let top_match = captured_bdd
    .iter()
    .find(|entry| top_dir.is_some() && top_dir == entry.get("outputDir").and_then(serde_json::Value::as_str))
    .or_else(|| (!matched_any_project && captured_bdd.len() == 1).then(|| &captured_bdd[0]));

  if let Some(bdd) = top_match {
    apply_bdd_entry(test_obj, bdd);
  }

  // Suites configured via `defineBddConfig(...)` bring their own step library;
  // default `builtinSteps` off unless explicitly configured so built-in Rust
  // steps never cause surprise ambiguities on unmodified playwright-bdd suites.
  if let Some(bdd) = bdd_table(test_obj) {
    bdd
      .entry("builtinSteps".to_string())
      .or_insert(serde_json::Value::Bool(false));
  }
}

/// The `bdd` table of `[test]` or of a project, made if it has none.
fn bdd_table(
  of: &mut serde_json::Map<String, serde_json::Value>,
) -> Option<&mut serde_json::Map<String, serde_json::Value>> {
  let table = of.entry("bdd".to_string());
  table.or_insert_with(|| serde_json::json!({})).as_object_mut()
}

fn apply_bdd_entry(target: &mut serde_json::Map<String, serde_json::Value>, bdd: &serde_json::Value) {
  let Some(bdd_obj) = bdd.as_object() else {
    return;
  };
  let root = bdd_obj
    .get("featuresRoot")
    .and_then(serde_json::Value::as_str)
    .map(str::trim)
    .filter(|s| !s.is_empty());

  let features = bdd_obj.get("features").or_else(|| bdd_obj.get("paths")).cloned();
  let features = features.or_else(|| Some(format!("{}/**/*.feature", root?.trim_end_matches('/')).into()));
  if let Some(features) = features {
    target.entry("testMatch".to_string()).or_insert(features);
  }

  let steps = ["steps", "require", "import"].iter().find_map(|key| bdd_obj.get(*key));
  let kept = [
    "tags",
    "language",
    "examplesTitleFormat",
    "worldParameters",
    "matchKeywords",
    "missingSteps",
  ];
  let kept = kept.iter().filter_map(|key| Some((*key, bdd_obj.get(*key)?)));
  if let Some(table) = bdd_table(target) {
    for (key, value) in steps.map(|steps| ("steps", steps)).into_iter().chain(kept) {
      table.entry(key.to_string()).or_insert_with(|| value.clone());
    }
  }

  // Drop synthetic `outputDir` (`testDir: '.features-gen'`) because ferridriver
  // runs `.feature` files directly from source without generating specs.
  if let Some(out_dir) = bdd_obj.get("outputDir").and_then(serde_json::Value::as_str)
    && target.get("testDir").and_then(serde_json::Value::as_str) == Some(out_dir)
  {
    target.remove("testDir");
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn normalize_playwright_config_wraps_flat_config_and_wires_define_bdd_config() {
    let mut doc = json!({
      "testDir": ".features-gen",
      "use": { "baseURL": "https://api.example.test" },
      "reporter": [["cucumber-json", { "outputFile": "out.json" }]]
    });
    let captured = vec![json!({
      "outputDir": ".features-gen",
      "features": "features/*.feature",
      "steps": "features/steps/*.ts",
      "tags": "@smoke",
      "language": "fr",
      "matchKeywords": true,
      "missingSteps": "skip-scenario"
    })];

    normalize_playwright_config(&mut doc, &captured);

    let test = doc["test"].as_object().expect("wrapped under test");
    assert_eq!(test.get("testDir"), None);
    assert_eq!(test["testMatch"], json!("features/*.feature"));
    assert_eq!(test["bdd"]["steps"], json!("features/steps/*.ts"));
    assert_eq!(test["bdd"]["tags"], json!("@smoke"));
    assert_eq!(test["bdd"]["language"], json!("fr"));
    assert_eq!(test["bdd"]["matchKeywords"], json!(true));
    assert_eq!(test["bdd"]["missingSteps"], json!("skip-scenario"));
    assert_eq!(test["bdd"]["builtinSteps"], json!(false));
    assert_eq!(test["use"]["baseURL"], json!("https://api.example.test"));
  }

  #[test]
  fn normalize_playwright_config_wires_per_project_define_bdd_project() {
    let mut doc = json!({
      "projects": [
        { "name": "api", "testDir": ".features-gen/api" },
        { "name": "ui", "testDir": ".features-gen/ui" }
      ]
    });
    let captured = vec![
      json!({ "name": "api", "outputDir": ".features-gen/api", "features": "api/*.feature", "steps": "api/*.ts" }),
      json!({ "name": "ui", "outputDir": ".features-gen/ui", "features": "ui/*.feature", "steps": "ui/*.ts" }),
    ];

    normalize_playwright_config(&mut doc, &captured);

    let projects = doc["test"]["projects"].as_array().expect("projects array");
    assert_eq!(projects[0]["testMatch"], json!("api/*.feature"));
    assert_eq!(projects[0].get("testDir"), None);
    assert_eq!(projects[1]["bdd"]["steps"], json!("ui/*.ts"));
    assert_eq!(projects[1].get("testDir"), None);
  }

  #[test]
  fn normalize_playwright_config_leaves_native_ferridriver_document_untouched() {
    let mut doc = json!({
      "test": { "workers": 4 }
    });
    normalize_playwright_config(&mut doc, &[]);
    assert_eq!(doc, json!({ "test": { "workers": 4 } }));
  }
}
