//! `ferridriver test` arguments.

use std::path::PathBuf;

use clap::Args;
use ferridriver_config::test::{TraceMode, UpdateSnapshotsMode, UpdateSourceMethod, VideoMode};

use super::browser::BrowserArgs;

#[expect(
  clippy::struct_excessive_bools,
  reason = "clap derives one independent `--flag` per bool; folding them into enums would change the command line"
)]
#[derive(Args)]
pub(crate) struct TestArgs {
  #[command(flatten)]
  pub config: super::ConfigSource,

  /// Tests to run: files, directories, globs, or regular expressions over a
  /// file's path. They narrow what the config's `testMatch` finds, and a file
  /// that is there runs also where `testMatch` misses it. `path:line` runs
  /// the test on that line.
  pub files: Vec<String>,

  /// Only tests whose full title matches this regular expression.
  #[arg(long, short = 'g', value_name = "REGEX", help_heading = "Selection")]
  pub grep: Option<String>,

  /// Leave out tests whose full title matches this regular expression.
  #[arg(long, short = 'G', value_name = "REGEX", help_heading = "Selection")]
  pub grep_invert: Option<String>,

  /// Only tests with these tags: `@smoke`, or an expression such as
  /// `@smoke and not (@slow or @wip)`.
  #[arg(long, value_name = "EXPR", help_heading = "Selection")]
  pub tag: Option<String>,

  /// Only these `[[test.projects]]`, repeatable; `*` stands for any text.
  #[arg(long, value_name = "NAME", help_heading = "Selection")]
  pub project: Vec<String>,

  /// Only the tests that failed in the previous run.
  #[arg(long, help_heading = "Selection")]
  pub last_failed: bool,

  /// Only test files changed since the given git ref (default HEAD).
  #[arg(long, value_name = "REF", num_args = 0..=1, default_missing_value = "HEAD", help_heading = "Selection")]
  pub only_changed: Option<String>,

  /// Only the test with this stable id (from `--list --format json`),
  /// repeatable. An id that matches no test is an error.
  #[arg(long, value_name = "ID", help_heading = "Selection")]
  pub test_id: Vec<String>,

  /// Only the tests whose stable ids this file lists, one per line
  /// (blank lines and `#` comments ignored). Combines with `--test-id`.
  #[arg(long, value_name = "FILE", help_heading = "Selection")]
  pub test_list: Option<PathBuf>,

  /// Only one part of the tests, `X/N` (`2/4` is the second of four), to
  /// spread a run over machines. A serial group always lands on one shard,
  /// and the assignment is the same from any working directory or machine.
  #[arg(long, value_name = "X/N", help_heading = "Selection")]
  pub shard: Option<String>,

  /// With `--shard`, place tests explicitly: a JSON object mapping stable
  /// test ids (from `--list --format json`) to 1-based shard indices, so an
  /// orchestrator can balance shards by duration. A test it does not name
  /// is hashed to a shard; a serial group follows any of its tests.
  #[arg(long, value_name = "FILE", requires = "shard", help_heading = "Selection")]
  pub shard_assignment: Option<PathBuf>,

  /// Succeed when there are no tests to run, which otherwise fails.
  #[arg(long, help_heading = "Selection")]
  pub pass_with_no_tests: bool,

  /// List the tests a run with these flags would execute, without running
  /// them, starting a web server or launching a browser. Steps of feature
  /// files that no definition matches, or several do, are listed too, and
  /// fail the listing where they would fail the run. With `--format json`,
  /// one document with a record per test.
  #[arg(long, conflicts_with_all = ["watch", "ui"], help_heading = "Instead of a run")]
  pub list: bool,

  /// List the step definitions that feature files can use, with their kind,
  /// expression and source. Supports `--format json`.
  #[arg(long, help_heading = "Instead of a run")]
  pub list_steps: bool,

  /// Match the steps of feature files with their definitions and report
  /// them, without running any.
  #[arg(long, help_heading = "Instead of a run")]
  pub dry_run: bool,

  /// Number of parallel workers, or a percentage of logical CPU cores
  /// (`50%`).
  #[arg(long, short = 'j', value_name = "N", value_parser = ferridriver_config::test::parse_workers, help_heading = "Run")]
  pub workers: Option<u32>,

  /// Run the tests of each file in parallel too.
  #[arg(long, help_heading = "Run")]
  pub fully_parallel: bool,

  /// Run a failing test again up to this many times.
  #[arg(long, value_name = "N", help_heading = "Run")]
  pub retries: Option<u32>,

  /// What one test may take, in milliseconds.
  #[arg(long, value_name = "MS", help_heading = "Run")]
  pub timeout: Option<u64>,

  /// Stop after the first failure.
  #[arg(short = 'x', conflicts_with = "max_failures", help_heading = "Run")]
  pub stop: bool,

  /// Stop after this many failures.
  #[arg(long, value_name = "N", help_heading = "Run")]
  pub max_failures: Option<u32>,

  /// Run each test this many times.
  #[arg(long, value_name = "N", help_heading = "Run")]
  pub repeat_each: Option<u32>,

  /// Run tests in a random order; pass a seed to reproduce a previous one.
  #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "SEED", help_heading = "Run")]
  pub shuffle: Option<String>,

  /// Fail when a test is marked to be the only one, for CI.
  #[arg(long, help_heading = "Run")]
  pub forbid_only: bool,

  /// Lay `[test.profiles.<name>]`, or a profile of a `cucumber.js`, over the
  /// config.
  #[arg(long, short = 'p', value_name = "NAME", help_heading = "Run")]
  pub profile: Option<String>,

  /// Files that define the steps of feature files, repeatable, in place of
  /// `[test.bdd] steps`.
  #[arg(long, value_name = "GLOB", help_heading = "Run")]
  pub steps: Vec<String>,

  /// Serve an extra import specifier from a native module, repeatable:
  /// `--module-alias @playwright/test=@ferridriver/test`. Merged on top
  /// of `[test].moduleAliases`; lets a suite written against another
  /// runner run byte-for-byte unmodified.
  #[arg(long, value_name = "SPECIFIER=NATIVE_MODULE", help_heading = "Run")]
  pub module_alias: Vec<String>,

  /// Run again when files change, with controls in the terminal where there
  /// is one.
  #[arg(long, conflicts_with = "ui", help_heading = "Work on tests")]
  pub watch: bool,

  /// Run, watch and step through tests in a page on localhost, with a
  /// trace of each.
  #[arg(long, help_heading = "Work on tests")]
  pub ui: bool,

  /// Port of the `--ui` page, 0 for any that is free. Opens no window.
  #[arg(long, value_name = "PORT", requires = "ui", help_heading = "Work on tests")]
  pub ui_port: Option<u16>,

  /// Stop the run and publish its live browser as a session, so a script
  /// can drive exactly the state it is in:
  ///
  ///   ferridriver run --session <id> --context <ctx> --eval "…"
  ///
  /// `--debug` stops in front of the first API call and steps from there
  /// (`testDebug.stepOver()`, `testDebug.pauseAt('spec.ts:42')`,
  /// `testDebug.resume()`). `--debug=fail` instead stops at the first
  /// failure, before teardown, with the page still on it.
  ///
  /// Forces one worker and stops after one failure: a parked worker beside
  /// running ones makes the output unreadable and the browser contended.
  #[arg(long, value_name = "WHERE", num_args = 0..=1, default_missing_value = "start", help_heading = "Work on tests")]
  pub debug: Option<ferridriver_test::debug::DebugMode>,

  /// Update snapshots with the actual results: `all`, `changed`,
  /// `missing`, `none` or `default`. A bare `-u` means `changed`.
  #[arg(
    long,
    short = 'u',
    value_name = "MODE",
    num_args = 0..=1,
    default_missing_value = "changed",
    value_parser = UpdateSnapshotsMode::parse,
    help_heading = "Snapshots"
  )]
  pub update_snapshots: Option<UpdateSnapshotsMode>,

  /// How to update a snapshot written in a test: `patch` (the default)
  /// writes a file for `git apply`, `3way` leaves both versions in the
  /// source between conflict markers, `overwrite` replaces it.
  #[arg(long, value_name = "METHOD", value_parser = UpdateSourceMethod::parse, help_heading = "Snapshots")]
  pub update_source_method: Option<UpdateSourceMethod>,

  /// Ignore screenshot and snapshot expectations.
  #[arg(long, help_heading = "Snapshots")]
  pub ignore_snapshots: bool,

  /// Reporter name, repeatable (e.g. `--reporter line --reporter junit`),
  /// optionally with a target: `--reporter junit=results.xml`.
  ///
  /// Terminal: `list` (default), `line`, `dot`, `failures`, `progress`, `github`,
  /// `tap`, `tap-flat`, `teamcity`, `usage`, `null`.
  /// Files: `json`, `junit`, `html`, `blob`, `markdown`, `ctrf`,
  /// `perfetto`, `allure`, `rerun`, `cucumber-json`, `messages`.
  /// Live: `stream` writes every event as a blob-schema JSON line as it
  /// happens, to stdout or `stream=fd:3`, `stream=stderr`, `stream=<path>`.
  ///
  /// File reporters write into the run's output directory; set paths and
  /// per-reporter options with `[[test.reporter]]` in the config file, or
  /// point one at a path with `FERRIDRIVER_<NAME>_OUTPUT_FILE`.
  #[arg(long, value_name = "NAME", help_heading = "Output")]
  pub reporter: Vec<String>,

  /// Reporter to add to the configured ones, repeatable; `--reporter`
  /// replaces them instead.
  #[arg(long, value_name = "NAME", help_heading = "Output")]
  pub add_reporter: Vec<String>,

  /// Directory for what tests leave behind, `test-results` by default.
  #[arg(long, value_name = "DIR", help_heading = "Output")]
  pub output: Option<PathBuf>,

  /// Which tests to record a trace of: `off`, `on`, `retain-on-failure`,
  /// `on-first-retry`, `on-all-retries`, `retain-on-first-failure` or
  /// `retain-on-failure-and-retries`.
  #[arg(long, value_name = "MODE", value_parser = TraceMode::parse, help_heading = "Output")]
  pub trace: Option<TraceMode>,

  /// Which tests to record a video of, as `--trace`.
  #[arg(long, value_name = "MODE", value_parser = VideoMode::parse, help_heading = "Output")]
  pub video: Option<VideoMode>,

  #[command(flatten)]
  pub browser: BrowserArgs,

  /// For `cargo test`, where the run has tests in Rust: `-- --release -p shop`.
  #[arg(last = true, value_name = "CARGO_ARGS")]
  pub cargo_args: Vec<String>,
}

impl TestArgs {
  /// The stable ids `--test-id` and `--test-list` select, in order.
  ///
  /// # Errors
  /// When the test list cannot be read.
  pub(crate) fn test_ids(&self) -> anyhow::Result<Vec<String>> {
    let mut ids = self.test_id.clone();
    if let Some(path) = &self.test_list {
      let text = std::fs::read_to_string(path)
        .map_err(|e| crate::error::usage(format!("--test-list {}: {e}", path.display())))?;
      ids.extend(
        text
          .lines()
          .map(str::trim)
          .filter(|line| !line.is_empty() && !line.starts_with('#'))
          .map(str::to_string),
      );
    }
    Ok(ids)
  }

  /// Read `--shard-assignment` and check every index against `--shard`.
  ///
  /// # Errors
  /// When the file cannot be read or parsed, or names a shard outside
  /// `1..=N`.
  pub(crate) fn shard_assignment(
    &self,
    shard: Option<&ferridriver_test::config::ShardArg>,
  ) -> anyhow::Result<Option<rustc_hash::FxHashMap<String, u32>>> {
    let (Some(path), Some(shard)) = (&self.shard_assignment, shard) else {
      return Ok(None);
    };
    let text = std::fs::read_to_string(path)
      .map_err(|e| crate::error::usage(format!("--shard-assignment {}: {e}", path.display())))?;
    let assignment: rustc_hash::FxHashMap<String, u32> = serde_json::from_str(&text).map_err(|e| {
      crate::error::usage(format!(
        "--shard-assignment {}: expected a JSON object of test id to shard index: {e}",
        path.display()
      ))
    })?;
    if let Some((id, index)) = assignment
      .iter()
      .find(|(_, index)| **index == 0 || **index > shard.total)
    {
      return Err(crate::error::usage(format!(
        "--shard-assignment {}: test {id} is assigned to shard {index}, outside 1..={}",
        path.display(),
        shard.total
      )));
    }
    Ok(Some(assignment))
  }

  /// Parse `--shard` into the runner's own type.
  ///
  /// # Errors
  /// When the spec is not `X/N` with `1 <= X <= N`.
  pub(crate) fn shard(&self) -> anyhow::Result<Option<ferridriver_test::config::ShardArg>> {
    self
      .shard
      .as_deref()
      .map(|spec| {
        ferridriver_test::config::ShardArg::parse(spec)
          .map_err(|e| crate::error::usage(format!("invalid --shard `{spec}`: {e}")))
      })
      .transpose()
  }
}

#[cfg(test)]
mod tests {
  use clap::Parser;

  use super::TestArgs;

  #[derive(Parser)]
  struct Wrapper {
    #[command(flatten)]
    test: TestArgs,
  }

  fn parse(line: &str) -> Result<TestArgs, clap::Error> {
    Wrapper::try_parse_from(line.split_whitespace()).map(|parsed| parsed.test)
  }

  #[test]
  fn cargo_gets_what_stands_after_the_dashes() {
    let args = parse("test a.spec.ts b.feature:3 -x -- --release -p shop").expect("valid");
    assert_eq!(args.files, ["a.spec.ts", "b.feature:3"]);
    assert_eq!(args.cargo_args, ["--release", "-p", "shop"]);
    assert!(args.stop);
  }

  #[test]
  fn what_contradicts_itself_is_refused() {
    for line in [
      "test -x --max-failures 2",
      "test --ui --watch",
      "test --list --ui",
      "test --ui-port 1",
    ] {
      assert!(parse(line).is_err(), "{line}");
    }
  }
}
