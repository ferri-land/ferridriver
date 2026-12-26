//! How long the modules of the test files took to load, for the reports that show it.

use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use crate::config::TestConfig;

/// The last load of the run's test files. Times are in milliseconds.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loads {
  /// From the files on disk to bytecode, over many threads.
  pub compile_ms: f64,
  /// All modules, one after the other.
  pub evaluate_ms: f64,
  /// How many modules there were, and how many of them were compiled before.
  pub modules: usize,
  pub cached: usize,
  /// The slowest first, as are the others.
  pub slowest: Vec<Load>,
  pub packages: Vec<Load>,
  pub files: Vec<Load>,
}

/// A module, or all of a package, or all that a test file imports.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Load {
  pub name: String,
  pub modules: usize,
  pub transform_ms: f64,
  pub bytecode_ms: f64,
  pub evaluate_ms: f64,
  /// The first module to import this one.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub imported_by: Option<String>,
  /// The most expensive packages and modules of a test file.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub parts: Vec<Load>,
}

static IS_SHOWN: AtomicBool = AtomicBool::new(false);
static LAST: RwLock<Option<Loads>> = RwLock::new(None);

/// Have every load from here on timed, for a page that shows it.
pub(crate) fn show() {
  IS_SHOWN.store(true, Ordering::Relaxed);
}

/// Whether anything of this run shows how long its files took to load.
#[must_use]
pub fn wanted(config: &TestConfig) -> bool {
  IS_SHOWN.load(Ordering::Relaxed) || config.run.reporter.iter().any(|reporter| reporter.name == "html")
}

pub fn publish(loads: Loads) {
  *LAST.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(loads);
}

#[must_use]
pub fn last() -> Option<Loads> {
  LAST.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}
