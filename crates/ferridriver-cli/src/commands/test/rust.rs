//! The tests that Cargo builds: which binaries have them, and what each has.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use ferridriver_test::config::{RustConfig, TestConfig};
use ferridriver_test::debug::DebugMode;
use ferridriver_test::model::TestPlan;
use ferridriver_test::remote::Binary;
use serde_json::Value;
use tokio::io::AsyncReadExt as _;

/// What to build, and where.
pub(super) struct Rust {
  pub config: RustConfig,
  /// `.rs` files that the command line names, instead of the targets of the config.
  pub files: Vec<PathBuf>,
  /// What stands after `--`.
  pub cargo_args: Vec<String>,
  pub debug: Option<DebugMode>,
}

/// A test target of a package in the workspace.
struct Target {
  package: String,
  name: String,
  source: PathBuf,
}

/// `path` in the one form that it has, if it is there.
fn on_disk(path: &Path) -> PathBuf {
  std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

struct Workspace {
  root: PathBuf,
  /// Each package with its directory.
  packages: Vec<(String, PathBuf)>,
  targets: Vec<Target>,
}

/// Run `cargo` to its end. What it says of its progress goes to the terminal.
async fn cargo(args: &[String], cwd: &Path, env: &BTreeMap<String, String>) -> Result<Vec<u8>, String> {
  let mut child = tokio::process::Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
    .args(args)
    .current_dir(cwd)
    .envs(env)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::inherit())
    .kill_on_drop(true)
    .spawn()
    .map_err(|error| format!("cargo: {error}"))?;
  let mut said = Vec::new();
  if let Some(mut stdout) = child.stdout.take() {
    let read = stdout.read_to_end(&mut said).await;
    read.map_err(|error| format!("cargo: {error}"))?;
  }
  let status = child.wait().await.map_err(|error| format!("cargo: {error}"))?;
  if status.success() {
    return Ok(said);
  }
  let errors: String = messages(&said).filter_map(|message| rendered(&message)).collect();
  Err(if errors.is_empty() {
    "the tests in Rust could not be built".to_owned()
  } else {
    errors
  })
}

fn messages(said: &[u8]) -> impl Iterator<Item = Value> {
  let lines = said.split(|byte| *byte == b'\n');
  lines.filter_map(|line| serde_json::from_slice(line).ok())
}

/// What the compiler says in `message`, if it is an error.
fn rendered(message: &Value) -> Option<String> {
  let of_compiler = &message["message"];
  let is_error = of_compiler["level"] == "error";
  is_error.then(|| of_compiler["rendered"].as_str().map(str::to_owned))?
}

fn to_args(args: &[&str]) -> Vec<String> {
  args.iter().map(|arg| (*arg).to_owned()).collect()
}

impl Workspace {
  async fn find(cwd: &Path) -> Result<Self, String> {
    let said = cargo(
      &to_args(&["metadata", "--no-deps", "--format-version", "1"]),
      cwd,
      &BTreeMap::new(),
    )
    .await?;
    let said: Value = serde_json::from_slice(&said).map_err(|error| format!("cargo metadata: {error}"))?;
    let (mut packages, mut targets) = (Vec::new(), Vec::new());
    for package in said["packages"].as_array().into_iter().flatten() {
      let dir = package["manifest_path"]
        .as_str()
        .and_then(|manifest| Path::new(manifest).parent());
      if let (Some(name), Some(dir)) = (package["name"].as_str(), dir) {
        packages.push((name.to_owned(), on_disk(dir)));
      }
      for target in package["targets"].as_array().into_iter().flatten() {
        let is_test = target["kind"]
          .as_array()
          .is_some_and(|kinds| kinds.iter().any(|kind| kind == "test"));
        if let (true, Some(package), Some(name), Some(source)) = (
          is_test,
          package["name"].as_str(),
          target["name"].as_str(),
          target["src_path"].as_str(),
        ) {
          targets.push(Target {
            package: package.to_owned(),
            name: name.to_owned(),
            source: on_disk(Path::new(source)),
          });
        }
      }
    }
    Ok(Self {
      root: said["workspace_root"].as_str().unwrap_or_default().into(),
      packages,
      targets,
    })
  }

  /// The target that `file` is a part of: its root, or a module in the directory of `main.rs`.
  fn target_of(&self, file: &Path) -> Option<&Target> {
    let same = |target: &&Target| target.source == file;
    let around = |target: &&Target| {
      let is_main = target.source.file_name().is_some_and(|name| name == "main.rs");
      is_main && target.source.parent().is_some_and(|dir| file.starts_with(dir))
    };
    let targets = || self.targets.iter();
    let deepest = |target: &&Target| target.source.components().count();
    targets()
      .find(same)
      .or_else(|| targets().filter(around).max_by_key(deepest))
  }

  /// The package that `file` is in.
  fn package_of(&self, file: &Path) -> Option<&str> {
    let around = self.packages.iter().filter(|(_, dir)| file.starts_with(dir));
    let deepest = around.max_by_key(|(_, dir)| dir.components().count());
    deepest.map(|(name, _)| name.as_str())
  }
}

impl Rust {
  /// Whether it has tests for this run at all, by what the config and the command line say.
  pub(super) fn of(config: &TestConfig, cwd: &Path, cargo_args: Vec<String>, debug: Option<DebugMode>) -> Option<Self> {
    let named = &config.command_line.files;
    let files: Vec<PathBuf> = named
      .iter()
      .filter(|file| ferridriver_test::files::is_rust(file))
      .map(|file| on_disk(&cwd.join(file)))
      .collect();
    // Only other files are named, or none and the config has nothing for Cargo.
    if files.is_empty() && (config.rust.is_none() || !named.is_empty()) {
      return None;
    }
    Some(Self {
      config: config.rust.clone().unwrap_or_default(),
      files,
      cargo_args,
      debug,
    })
  }

  fn build_args(&self, workspace: &Workspace) -> Result<Vec<String>, String> {
    let mut args = to_args(&["test", "--no-run", "--message-format=json-render-diagnostics"]);
    if self.files.is_empty() && self.config.packages.is_empty() {
      args.push("--workspace".to_owned());
    }
    let mut name = |flag: &str, value: &str| args.extend([flag.to_owned(), value.to_owned()]);
    if self.files.is_empty() {
      self
        .config
        .packages
        .iter()
        .for_each(|package| name("--package", package));
      self.config.targets.iter().for_each(|target| name("--test", target));
      if self.config.targets.is_empty() {
        name("--test", "*");
      }
    }
    for file in &self.files {
      if let Some(target) = workspace.target_of(file) {
        name("--package", &target.package);
        name("--test", &target.name);
        continue;
      }
      // A module may be of any target there, which only the compiler knows.
      let package = workspace.package_of(file);
      let package =
        package.ok_or_else(|| format!("{}: no package of a Cargo workspace has this file", file.display()))?;
      name("--package", package);
      name("--test", "*");
    }
    if !self.config.features.is_empty() {
      name("--features", &self.config.features.join(","));
    }
    if let Some(profile) = &self.config.profile {
      name("--profile", profile);
    }
    args.extend(self.cargo_args.iter().cloned());
    Ok(args)
  }

  /// Build them, and ask each binary what it has.
  pub(super) async fn plan(&self, config: &TestConfig, cwd: &Path) -> Result<TestPlan, String> {
    let workspace = Workspace::find(cwd).await?;
    let said = cargo(&self.build_args(&workspace)?, cwd, &self.config.env).await?;
    let binaries = messages(&said).filter_map(|message| self.binary(&message, &workspace));
    let asked = binaries.map(|binary| binary.tests(config, cwd));
    let mut plan = TestPlan::default();
    // Those that are no harnesses of ours have nothing for this run.
    for found in futures::future::try_join_all(asked).await?.into_iter().flatten() {
      plan.total_tests += found.total_tests;
      plan.suites.extend(found.suites);
    }
    Ok(plan)
  }

  /// The test binary that `message` of Cargo is about.
  fn binary(&self, message: &Value, workspace: &Workspace) -> Option<Binary> {
    if message["reason"] != "compiler-artifact" || message["profile"]["test"] != true {
      return None;
    }
    let package = Path::new(message["manifest_path"].as_str()?).parent()?.to_path_buf();
    let mut env = vec![("CARGO_MANIFEST_DIR".to_owned(), package.display().to_string())];
    env.extend(
      self
        .config
        .env
        .iter()
        .map(|(name, value)| (name.clone(), value.clone())),
    );
    Some(Binary {
      name: message["target"]["name"].as_str()?.to_owned(),
      path: message["executable"].as_str()?.into(),
      package,
      workspace: workspace.root.clone(),
      env,
      debug: self.debug,
    })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn workspace() -> Workspace {
    let target = |name: &str, source: &str| Target {
      package: "shop".into(),
      name: name.into(),
      source: source.into(),
    };
    Workspace {
      root: "/w".into(),
      packages: vec![("shop".into(), "/w".into())],
      targets: vec![
        target("cart", "/w/tests/cart.rs"),
        target("e2e", "/w/tests/e2e/main.rs"),
      ],
    }
  }

  fn rust(files: &[&str]) -> Rust {
    Rust {
      config: RustConfig::default(),
      files: files.iter().map(PathBuf::from).collect(),
      cargo_args: vec!["--locked".into()],
      debug: None,
    }
  }

  #[test]
  fn a_file_is_built_by_the_target_that_has_it() {
    let args = |files: &[&str]| rust(files).build_args(&workspace()).map(|args| args[3..].join(" "));
    assert_eq!(args(&[]).as_deref(), Ok("--workspace --test * --locked"));
    assert_eq!(
      args(&["/w/tests/cart.rs"]).as_deref(),
      Ok("--package shop --test cart --locked")
    );
    assert_eq!(
      args(&["/w/tests/e2e/login.rs"]).as_deref(),
      Ok("--package shop --test e2e --locked")
    );
    assert_eq!(
      args(&["/w/tests/support/app.rs"]).as_deref(),
      Ok("--package shop --test * --locked")
    );
    assert!(args(&["/elsewhere/lib.rs"]).is_err());
  }

  #[test]
  fn an_error_of_the_compiler_is_what_it_rendered() {
    let said = br#"{"reason":"compiler-message","message":{"level":"warning","rendered":"unused"}}
{"reason":"compiler-message","message":{"level":"error","rendered":"error[E0425]: cannot find `x`"}}"#;
    let errors: Vec<String> = messages(said).filter_map(|message| rendered(&message)).collect();
    assert_eq!(errors, ["error[E0425]: cannot find `x`"]);
  }
}
