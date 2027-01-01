//! Which features a test needs, and why a browser cannot run it that lacks one.
//!
//! A need is an annotation of the test, so reports name it whether the test ran or not.

use std::sync::Arc;

use ferridriver::backend::Session;
use ferridriver::{Browser, Feature, UnknownFeature};

use crate::browser_host::{WORKER_OPTIONS, launch_of};
use crate::config::TestConfig;
use crate::model::{TestAnnotation, TestCase};

/// What `test()` calls the detail, and the type of the annotation.
pub const NEEDS: &str = "needs";

/// That a test needs the feature of this name.
#[must_use]
pub fn annotation(feature: &str) -> TestAnnotation {
  TestAnnotation::Info {
    type_name: NEEDS.to_owned(),
    description: feature.to_owned(),
  }
}

/// The features that `annotations` say are needed, each once.
///
/// # Errors
///
/// For a name that is no feature's.
pub fn of(annotations: &[TestAnnotation]) -> Result<Vec<Feature>, UnknownFeature> {
  let named = annotations.iter().filter_map(|annotation| match annotation {
    TestAnnotation::Info { type_name, description } if type_name == NEEDS => Some(description),
    _ => None,
  });
  let mut needed = Vec::new();
  for name in named {
    let feature = name.parse()?;
    if !needed.contains(&feature) {
      needed.push(feature);
    }
  }
  Ok(needed)
}

/// Why the browser of `config` cannot run `test`, as far as is known before it starts.
pub(crate) fn unmet(test: &TestCase, config: &TestConfig) -> Vec<String> {
  let needed = match of(&test.annotations) {
    Ok(needed) if needed.is_empty() => return Vec::new(),
    Ok(needed) => needed,
    // An annotation of a test's own may have the same type.
    Err(unknown) => return vec![unknown.to_string()],
  };
  let Some(browser) = foreseen(test, config) else {
    return Vec::new();
  };
  let refused = needed.into_iter().filter_map(|feature| browser.require(feature).err());
  refused.map(|refused| refused.to_string()).collect()
}

/// `None` where the options make no browser, which the run then says.
fn foreseen(test: &TestCase, config: &TestConfig) -> Option<Arc<Session>> {
  let used = test.use_options.as_ref().and_then(serde_json::Value::as_object);
  let asked = used
    .into_iter()
    .flatten()
    .filter(|(name, _)| WORKER_OPTIONS.contains(&name.as_str()));
  let asked: serde_json::Map<_, _> = asked.map(|(name, value)| (name.clone(), value.clone())).collect();
  let (plan, connection) = if asked.is_empty() {
    launch_of(config)
  } else {
    launch_of(&config.with_worker_options(&asked.into()).ok()?)
  }
  .ok()?;
  Session::foreseen(&plan, &connection)
}

/// Why `browser`, which has told what it is, cannot run a test that needs all of `needed`.
pub(crate) fn unmet_by(browser: &Browser, needed: &[Feature]) -> Vec<String> {
  let refused = needed.iter().filter_map(|feature| browser.require(*feature).err());
  refused.map(|refused| refused.to_string()).collect()
}
