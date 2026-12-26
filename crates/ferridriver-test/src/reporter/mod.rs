//! The reporters of `ferrijs-test-runner`, and beside them ferridriver's own: the HTML report and
//! those that Cucumber has.

pub mod bdd;
pub mod html;
pub mod store;

use std::path::Path;
use std::sync::Arc;

pub use ferrijs_test_runner::reporter::*;

use crate::config::{ReporterConfig, RunConfig};

/// The names of ferridriver's own reporters, which come before [`REPORTER_NAMES`].
pub const OWN_REPORTER_NAMES: &[&str] = &["html", "cucumber-json", "cucumber-html", "messages", "usage"];

/// Makes ferridriver's own reporters, and asks `next` for any other name: a module of the project,
/// or one of an extension.
struct OwnReporters {
  next: Option<Arc<dyn ReporterFactory>>,
}

impl ReporterFactory for OwnReporters {
  fn create(&self, entry: &ReporterConfig, config: &RunConfig, mode: ReporterMode) -> Option<Box<dyn Reporter>> {
    own_reporter(entry, config, mode).or_else(|| self.next.as_ref()?.create(entry, config, mode))
  }
}

/// Have `next` make the reporters that neither the runner nor ferridriver knows.
pub fn install_reporters(next: Option<Arc<dyn ReporterFactory>>) {
  set_reporter_factory(Arc::new(OwnReporters { next }));
}

/// The reporters that `entries` name, ferridriver's own among them.
#[must_use]
pub fn create_reporters_mode(entries: &[ReporterConfig], config: &RunConfig, mode: ReporterMode) -> ReporterSet {
  crate::product::install();
  ferrijs_test_runner::reporter::create_reporters_mode(entries, config, mode)
}

fn own_reporter(entry: &ReporterConfig, config: &RunConfig, mode: ReporterMode) -> Option<Box<dyn Reporter>> {
  let opts = &entry.options;
  let output_dir: &Path = &config.output_dir;
  let out = |default_name: &str| base::resolve_output_file(&entry.name, opts, output_dir, default_name);
  Some(match entry.name.as_str() {
    "html" => {
      let mut reporter = html::HtmlReporter::new(out("report.html"))
        .with_attachments_base(base::str_option(opts, "attachmentsBaseURL"))
        .with_title(base::str_option(opts, "title"))
        .with_no_snippets(base::bool_option(opts, "html", "noSnippets"))
        .with_merge_files(base::bool_option(opts, "html", "mergeFiles"))
        .with_only_failures(base::bool_option(opts, "html", "onlyFailures"))
        .with_no_copy_prompt(base::bool_option(opts, "html", "noCopyPrompt"));
      // Only someone at a terminal who ran the tests has a use for a window.
      if mode == ReporterMode::Test
        && std::env::var_os("CI").is_none()
        && std::io::IsTerminal::is_terminal(&std::io::stdin())
      {
        let open = std::env::var("FERRIDRIVER_HTML_OPEN").ok();
        let open = open.or_else(|| base::str_option(opts, "open"));
        reporter = reporter.with_open_mode(html::OpenMode::parse(open.as_deref().unwrap_or("on-failure")));
      }
      Box::new(reporter)
    },
    "cucumber-json" | "cucumber" => {
      Box::new(bdd::cucumber_json::CucumberJsonReporter::new(out("cucumber.json")).with_options(opts, config))
    },
    "messages" | "ndjson" => {
      Box::new(bdd::messages::CucumberMessagesReporter::new(out("cucumber-messages.ndjson")).with_options(opts))
    },
    "cucumber-html" => Box::new(bdd::html::CucumberHtmlReporter::new(out("cucumber.html")).with_options(opts)),
    "usage" => Box::new(bdd::usage::UsageReporter::new()),
    _ => return None,
  })
}

/// Our statuses in Playwright's vocabulary. `flaky` is not a result
/// status there — it is a test that failed once and passed on a retry,
/// which the receiver works out from the results it has.
pub(crate) fn status_name(status: crate::model::TestStatus) -> &'static str {
  use crate::model::TestStatus;
  match status {
    TestStatus::Passed | TestStatus::Flaky => "passed",
    TestStatus::Failed => "failed",
    TestStatus::TimedOut => "timedOut",
    TestStatus::Skipped => "skipped",
    TestStatus::Interrupted => "interrupted",
  }
}

#[cfg(test)]
mod tests {
  use std::collections::BTreeMap;

  use super::*;

  #[tokio::test]
  async fn the_html_reporter_takes_its_options_in_either_spelling() {
    install_reporters(None);
    for key in ["noCopyPrompt", "no_copy_prompt"] {
      let dir = tempfile::tempdir().expect("tempdir");
      let config = RunConfig {
        output_dir: dir.path().to_path_buf(),
        ..RunConfig::default()
      };
      let entry = ReporterConfig {
        name: "html".into(),
        options: BTreeMap::from([(key.to_owned(), serde_json::json!(true))]),
      };
      let mut set = create_reporters_mode(&[entry], &config, ReporterMode::Merge);
      set.finalize().await;
      let written = std::fs::read_to_string(dir.path().join("report.html")).expect("html");
      assert!(written.contains("\"noCopyPrompt\":true"), "{key}");
    }
  }

  #[test]
  fn every_own_name_makes_a_reporter() {
    let config = RunConfig::default();
    for name in OWN_REPORTER_NAMES {
      assert!(
        own_reporter(&ReporterConfig::named(*name), &config, ReporterMode::Test).is_some(),
        "{name}"
      );
    }
    assert!(own_reporter(&ReporterConfig::named("list"), &config, ReporterMode::Test).is_none());
  }
}
