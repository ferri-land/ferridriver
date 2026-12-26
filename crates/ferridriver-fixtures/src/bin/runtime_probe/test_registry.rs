use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use ferridriver_script::CompiledBundleExt as _;
use ferridriver_script::ferrijs_test::test_api::CollectedAnnotation;
use ferridriver_script::test_files::{Variables, frontend};
use ferridriver_test::config::RunConfig;
use serde_json::{Value, json};

fn annotations(items: &[CollectedAnnotation]) -> Vec<Value> {
  items
    .iter()
    .map(|item| {
      json!({
        "kind": item.kind, "value": item.value, "description": item.description,
      })
    })
    .collect()
}

pub(crate) async fn collect(root: &Path, entries: Vec<PathBuf>) -> Result<Value> {
  let frontend = frontend(root, Variables::new());
  let source = frontend.load_files(entries, &RunConfig::default(), root).await?;
  let source = source.context("no test files")?;
  let (bundle, registry) = (&source.bundle, &source.collected);
  // Those that every file has are no part of what this one registered.
  let built_in = registry.fixture_sets.first().map_or(0, Vec::len);
  let own_sets: Vec<Vec<usize>> = registry
    .fixture_sets
    .iter()
    .map(|set| set.iter().filter_map(|at| at.checked_sub(built_in)).collect())
    .collect();
  Ok(json!({
    "hasOnly": registry.has_only,
    "tests": registry.tests.iter().map(|test| json!({
      "title": test.title, "suite": test.suite, "annotations": annotations(&test.annotations),
      "timeoutMs": test.timeout_ms, "retries": test.retries, "requested": test.requested,
      "fixtureSet": test.fixture_set, "hasEachArg": test.has_each_arg,
      "line": test.line, "col": test.col, "source": bundle.remap_frame(&test.file, test.line, test.col),
    })).collect::<Vec<_>>(),
    "suites": registry.suites.iter().map(|suite| json!({
      "name": suite.name, "parent": suite.parent, "mode": suite.mode,
      "annotations": annotations(&suite.annotations), "useOptions": suite.use_options,
      "retries": suite.retries, "timeoutMs": suite.timeout_ms,
    })).collect::<Vec<_>>(),
    "hooks": registry.hooks.iter().map(|hook| json!({
      "kind": hook.kind, "suite": hook.suite, "requested": hook.requested,
    })).collect::<Vec<_>>(),
    "fixtures": registry.fixtures.iter().skip(built_in).map(|fixture| json!({
      "name": fixture.name, "deps": fixture.deps, "option": fixture.option,
    })).collect::<Vec<_>>(),
    "fixtureSets": own_sets,
    "fileUse": registry.file_use.iter().map(|item| json!({
      "options": item.options, "line": item.line,
    })).collect::<Vec<_>>(),
    "fileAnnotations": registry.file_annotations.iter().map(|item| json!({
      "annotations": annotations(std::slice::from_ref(&item.annotation)),
    })).collect::<Vec<_>>(),
  }))
}
