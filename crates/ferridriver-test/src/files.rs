//! Which files hold the tests of a run. `testMatch` names them all, and what kind of tests one
//! holds is said by its extension.

use std::path::{Path, PathBuf};

use crate::config::{FilePattern, ProjectConfig, TestConfig};
use crate::discovery::{FileFilter, FileMatcher};

/// What a config that names no files means: Playwright's specs, and features.
const DEFAULT_TEST_MATCH: &[&str] = &[
  "**/*.{spec,test}.{js,jsx,ts,tsx,mjs,mjsx,mts,mtsx,cjs,cjsx,cts,ctsx}",
  "**/*.feature",
  "**/*.feature.md",
];

#[must_use]
pub fn is_feature(path: &Path) -> bool {
  let name = path.file_name().unwrap_or_default().to_string_lossy();
  name.ends_with(".feature") || name.ends_with(".feature.md")
}

#[must_use]
pub fn is_rust(path: &Path) -> bool {
  path.extension().is_some_and(|extension| extension == "rs")
}

/// The pattern that names `file` and no other.
#[must_use]
pub fn only(file: &Path) -> FilePattern {
  let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
  glob::Pattern::escape(&file.to_string_lossy()).as_str().into()
}

/// Give `config` the default files, where it names neither tests nor scripts.
pub fn set_default_match(config: &mut TestConfig) {
  if config.run.test_match.is_empty() && config.script_match.is_empty() {
    config.run.test_match = DEFAULT_TEST_MATCH.iter().map(|pattern| (*pattern).into()).collect();
  }
}

/// The test files of `config` that `is_wanted` takes, by its `testMatch`, `testDir` and
/// `testIgnore`.
///
/// With projects, each has its own files, as Playwright's `collectFilesForProject` does. These
/// are the files of all, of which the runner gives each project only its own. A file that the
/// command line names is there in any case.
#[must_use]
pub fn discover(config: &TestConfig, cwd: &Path, is_wanted: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
  let mut files: Vec<PathBuf> = config.command_line.files.iter().map(|file| cwd.join(file)).collect();
  files.retain(|file| is_wanted(file));
  let mut add = |mut config: TestConfig| {
    set_default_match(&mut config);
    files.extend(matching(&config, cwd, &config.run.test_match, &is_wanted));
  };
  if config.run.projects.is_empty() {
    add(config.clone());
  }
  // Each has been read once, with the config.
  for project in &config.run.projects {
    if let Ok(merged) = config.merge_project(project) {
      add(*merged);
    }
  }
  // What is not asked for need not even be read. A project that others need has all of its files.
  let projects = &config.run.projects;
  let needs_others = |project: &ProjectConfig| !project.dependencies.is_empty() || project.teardown.is_some();
  let asked = FileFilter::new(&config.command_line.patterns, cwd);
  if !asked.is_empty() && !projects.iter().any(needs_others) {
    files.retain(|file| asked.matches(file));
  }
  files.sort();
  files.dedup();
  files
}

/// The files of `config` that `patterns` name and `is_wanted` takes.
#[must_use]
pub fn matching<P: Clone + Into<FilePattern>>(
  config: &TestConfig,
  cwd: &Path,
  patterns: &[P],
  is_wanted: impl Fn(&Path) -> bool,
) -> Vec<PathBuf> {
  let base = match &config.run.test_dir {
    Some(dir) => cwd.join(dir),
    None => cwd.to_path_buf(),
  };
  let ignore = FileMatcher::new(&config.run.test_ignore);
  let git = config
    .run
    .respects_git_ignore()
    .then(|| crate::git_ignore::GitIgnore::below(&base));
  // A path that leads out of the test directory names files on its own.
  let (elsewhere, within): (Vec<FilePattern>, Vec<FilePattern>) = patterns
    .iter()
    .map(|pattern| pattern.clone().into())
    .partition(|pattern| match pattern {
      FilePattern::Glob(glob) => Path::new(glob).is_absolute() || glob.starts_with(".."),
      FilePattern::RegExp(_) => false,
    });
  let mut files: Vec<PathBuf> = elsewhere
    .iter()
    .filter_map(|pattern| glob::glob(&base.join(pattern.to_string()).to_string_lossy()).ok())
    .flat_map(Iterator::flatten)
    .collect();
  let within = FileMatcher::new(&within);
  if !within.is_empty() {
    let left_out = |path: &Path, is_folder: bool| {
      (is_folder && ignore.covers(path)) || git.as_ref().is_some_and(|git| git.ignores(path, is_folder))
    };
    collect_files(&base, &left_out, &mut |file| {
      if within.matches(&file) {
        files.push(file);
      }
    });
  }
  files.retain(|file| is_wanted(file) && !ignore.matches(file));
  files.sort();
  files.dedup();
  files
}

/// Every file under `directory`, leaving out what Playwright's `collectFiles` does and what
/// `left_out` says of a path and whether it is a folder.
fn collect_files(directory: &Path, left_out: &impl Fn(&Path, bool) -> bool, found: &mut impl FnMut(PathBuf)) {
  let Ok(entries) = std::fs::read_dir(directory) else {
    return;
  };
  for entry in entries.flatten() {
    let path = entry.path();
    // Not through a linked directory, which may lead back here.
    if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
      let name = entry.file_name();
      if name != "node_modules" && name != ".git" && !left_out(&path, true) {
        collect_files(&path, left_out, found);
      }
    } else if path.is_file() && !left_out(&path, false) {
      found(path);
    }
  }
}
