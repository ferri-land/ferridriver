use std::path::{Path, PathBuf};
use std::time::Duration;

use ferridriver_error::{FerriError, Result};
use ferridriver_process::process::output;

use super::{BrowserInstaller, InstallProgress, backend_err, install_lock, sha256_hex};

const NODE_VERSION: &str = "26.15.1";
const APPIUM_VERSION: &str = "4.2.0";
const XCUITEST_VERSION: &str = "13.17.10";
/// Appium's iOS libraries, developed together and built from one tree: the
/// directory, the package and its version.
const LIBRARIES: [(&str, &str, &str); 3] = [
  ("remote-debugger", "appium-remote-debugger", "19.3.12"),
  ("simulator", "appium-ios-simulator", "11.4.0"),
  ("webdriveragent", "appium-webdriveragent", "17.8.3"),
];
const LIBRARIES_REVISION: &str = "680e1a21fe32f72845686fe3f2b9de24872758e8";
const LIBRARIES_DIGEST: &str = "af16002a90e0d095b6585ffc453afe28bb7e1c2260e94d8f8ab1a0c71efe9c29";
const LIBRARIES_PATCH: &str = include_str!("appium-ios.patch");
const XCUITEST_REVISION: &str = "e309045b410be795bdf242442509bf24d074a85d";
const XCUITEST_DIGEST: &str = "1d3832457851549079747c681c47c4c34e9595eda3304a841c17ab56c20d1f39";
const XCUITEST_PATCH: &str = include_str!("appium-xcuitest-driver.patch");

impl BrowserInstaller {
  /// # Errors
  ///
  /// Requires macOS with configured Xcode and reports dependency installation
  /// failures without replacing existing installations.
  pub async fn install_ios<F>(&self, progress: F) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    if !cfg!(target_os = "macos") {
      return Err(FerriError::unavailable(
        "Managed iOS simulators require macOS and Xcode; connect to a remote iOS endpoint on this platform",
      ));
    }
    tokio::time::timeout(Duration::from_mins(30), self.prepare_ios(progress))
      .await
      .map_err(|_| FerriError::timeout("installing iOS dependencies", 1_800_000))?
  }

  async fn prepare_ios<F>(&self, progress: F) -> Result<String>
  where
    F: Fn(InstallProgress),
  {
    progress(InstallProgress::Resolving);
    validate_xcode().await?;

    let parent = self.cache_dir.join("ios");
    tokio::fs::create_dir_all(&parent).await?;
    let _lock = install_lock(&parent.join(".install.lock")).await?;
    ensure_runtime().await?;
    let revision = format!(
      "appium-{APPIUM_VERSION}-xcuitest-{XCUITEST_VERSION}-{}-{}-",
      std::env::consts::ARCH,
      dependency_revision()
    );
    if let Some(root) = cached_installation(&parent, &revision).await? {
      verify_installation(&root).await?;
      progress(InstallProgress::Complete {
        version: installed_version(),
        path: root.display().to_string(),
      });
      return Ok(root.display().to_string());
    }
    // Preserve failed attempts while allowing a later install to complete independently.
    let root = tempfile::Builder::new().prefix(&revision).tempdir_in(&parent)?.keep();
    let marker = root.join("ready.json");
    let (arch, digest) = node_archive(std::env::consts::ARCH)?;
    let node_name = format!("node-v{NODE_VERSION}-darwin-{arch}");
    self
      .install_ios_archive(
        &format!("https://nodejs.org/dist/v{NODE_VERSION}/{node_name}.tar.gz"),
        digest,
        &root.join("node.tar.gz"),
        &root,
        &progress,
      )
      .await?;
    tokio::fs::rename(root.join(node_name), root.join("node")).await?;
    self.build_libraries(&root, &progress).await?;
    self.build_xcuitest(&root, &progress).await?;

    tokio::fs::write(
      root.join("package.json"),
      serde_json::to_vec_pretty(&serde_json::json!({
        "private": true,
        "dependencies": {
          "appium": APPIUM_VERSION,
          "appium-xcuitest-driver": format!("file:./appium-xcuitest-driver-{XCUITEST_VERSION}.tgz"),
        }
      }))?,
    )
    .await?;
    npm(&root, &root, &["install", "--package-lock=true"]).await?;
    // npm takes the driver's own dependencies from the registry, unpatched.
    let mut args = vec!["install".to_string(), "--package-lock=true".into()];
    args.extend(library_archives("../.."));
    npm(&root, &root.join("node_modules/appium-xcuitest-driver"), &args).await?;
    // Verify the dependency actually resolved by XCUITest, not a root-level copy.
    verify_installation(&root).await?;
    register_driver(&root).await?;
    tokio::fs::write(marker, serde_json::to_vec_pretty(&installation_metadata())?).await?;
    progress(InstallProgress::Complete {
      version: installed_version(),
      path: root.display().to_string(),
    });
    Ok(root.display().to_string())
  }

  async fn build_libraries<F>(&self, root: &Path, progress: &F) -> Result<()>
  where
    F: Fn(InstallProgress),
  {
    let (revision, digest) = (LIBRARIES_REVISION, LIBRARIES_DIGEST);
    let source = self
      .patched_source(root, "appium-ios", revision, digest, LIBRARIES_PATCH, progress)
      .await?;
    // The scripts would build native parts of packages that are not used from here.
    npm(root, &source, &["ci", "--ignore-scripts"]).await?;
    for (directory, _, _) in LIBRARIES {
      let package = source.join("packages").join(directory);
      npm(root, &package, &["run", "build"]).await?;
      npm(
        root,
        &package,
        &["pack", "--ignore-scripts", "--pack-destination", "../../.."],
      )
      .await?;
    }
    Ok(())
  }

  async fn build_xcuitest<F>(&self, root: &Path, progress: &F) -> Result<()>
  where
    F: Fn(InstallProgress),
  {
    let (revision, digest) = (XCUITEST_REVISION, XCUITEST_DIGEST);
    let source = self
      .patched_source(
        root,
        "appium-xcuitest-driver",
        revision,
        digest,
        XCUITEST_PATCH,
        progress,
      )
      .await?;
    let mut args = vec!["install".to_string(), "--no-save".into(), "--ignore-scripts".into()];
    args.extend(library_archives(".."));
    npm(root, &source, &args).await?;
    npm(root, &source, &["run", "build"]).await?;
    npm(root, &source, &["pack", "--ignore-scripts", "--pack-destination", ".."]).await
  }

  async fn patched_source<F>(
    &self,
    root: &Path,
    name: &str,
    revision: &str,
    digest: &str,
    patch_source: &str,
    progress: &F,
  ) -> Result<PathBuf>
  where
    F: Fn(InstallProgress),
  {
    self
      .install_ios_archive(
        &format!("https://codeload.github.com/appium/{name}/tar.gz/{revision}"),
        digest,
        &root.join(format!("{name}.tar.gz")),
        root,
        progress,
      )
      .await?;
    let source = root.join(format!("{name}-{revision}"));
    let mut patch = tokio::process::Command::new("/usr/bin/patch");
    // Without fuzz: a hunk that no longer fits exactly can land in another function.
    patch
      .args(["--batch", "--forward", "--fuzz=0", "-p1"])
      .current_dir(&source);
    output(patch, Some(patch_source.as_bytes()), Some(Duration::from_secs(30))).await?;
    Ok(source)
  }

  async fn install_ios_archive<F>(
    &self,
    url: &str,
    digest: &str,
    archive: &Path,
    destination: &Path,
    progress: &F,
  ) -> Result<()>
  where
    F: Fn(InstallProgress),
  {
    self.download_file(url, archive, progress).await?;
    if sha256_hex(&tokio::fs::read(archive).await?) != digest {
      return Err(backend_err("iOS dependency archive checksum mismatch"));
    }
    let archive = archive.to_path_buf();
    let destination = destination.to_path_buf();
    tokio::task::spawn_blocking(move || {
      tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(archive)?)).unpack(destination)
    })
    .await
    .map_err(backend_err)??;
    Ok(())
  }
}

fn installed_version() -> String {
  format!("Appium {APPIUM_VERSION} / XCUITest {XCUITEST_VERSION}")
}

/// The archives `build_libraries` packs, seen from a directory that `root`
/// leads out of.
fn library_archives(root: &str) -> impl Iterator<Item = String> {
  LIBRARIES
    .iter()
    .map(move |(_, name, version)| format!("{root}/{name}-{version}.tgz"))
}

fn installation_metadata() -> serde_json::Value {
  serde_json::json!({
    "appium": APPIUM_VERSION, "xcuitest": XCUITEST_VERSION, "node": NODE_VERSION,
    "librariesRevision": LIBRARIES_REVISION,
    "librariesPatchSha256": sha256_hex(LIBRARIES_PATCH.as_bytes()),
    "xcuitestRevision": XCUITEST_REVISION,
    "xcuitestPatchSha256": sha256_hex(XCUITEST_PATCH.as_bytes())
  })
}

fn dependency_revision() -> String {
  let pins = [
    NODE_VERSION,
    APPIUM_VERSION,
    LIBRARIES_REVISION,
    XCUITEST_REVISION,
    LIBRARIES_PATCH,
    XCUITEST_PATCH,
  ];
  sha256_hex(pins.join("\0").as_bytes())
}

async fn validate_xcode() -> Result<()> {
  let mut xcode = tokio::process::Command::new("/usr/bin/xcrun");
  xcode.args(["--find", "simctl"]);
  output(xcode, None, Some(Duration::from_secs(30))).await?;
  let mut setup = tokio::process::Command::new("/usr/bin/xcodebuild");
  setup.arg("-checkFirstLaunchStatus");
  output(setup, None, Some(Duration::from_secs(30))).await?;
  Ok(())
}

async fn cached_installation(parent: &Path, revision: &str) -> Result<Option<PathBuf>> {
  let mut entries = tokio::fs::read_dir(parent).await?;
  while let Some(entry) = entries.next_entry().await? {
    if entry.file_name().to_string_lossy().starts_with(revision)
      && entry.file_type().await?.is_dir()
      && entry.path().join("ready.json").is_file()
    {
      return Ok(Some(entry.path()));
    }
  }
  Ok(None)
}

fn node_archive(arch: &str) -> Result<(&'static str, &'static str)> {
  match arch {
    "x86_64" => Ok((
      "x64",
      "e03baed9ebdf74d98987bff133984d3546458ace517fe6669c6e995ff0c61a32",
    )),
    "aarch64" => Ok((
      "arm64",
      "61736b6519adcc3142aba5a7cffe0763cd750f96b58a27ea4c95f109d9fe6515",
    )),
    _ => Err(FerriError::unavailable(format!(
      "iOS dependency host architecture {arch}"
    ))),
  }
}

async fn ensure_runtime() -> Result<()> {
  if installed_runtime().await? {
    return Ok(());
  }
  let mut command = tokio::process::Command::new("/usr/bin/xcodebuild");
  command.args(["-downloadPlatform", "iOS"]);
  output(command, None, Some(Duration::from_mins(25))).await?;
  if !installed_runtime().await? {
    return Err(backend_err(
      "Xcode did not install an available iOS simulator runtime for this host",
    ));
  }
  Ok(())
}

async fn installed_runtime() -> Result<bool> {
  let mut command = tokio::process::Command::new("/usr/bin/xcrun");
  command.args(["simctl", "list", "runtimes", "--json"]);
  let listing = output(command, None, Some(Duration::from_secs(30))).await?;
  has_runtime(&serde_json::from_str(&listing)?, std::env::consts::ARCH)
}

fn has_runtime(listing: &serde_json::Value, arch: &str) -> Result<bool> {
  let arch = if arch == "aarch64" { "arm64" } else { arch };
  let runtimes = listing["runtimes"]
    .as_array()
    .ok_or_else(|| backend_err("simctl did not return a runtime list"))?;
  Ok(runtimes.iter().any(|runtime| {
    runtime["isAvailable"] == true
      && runtime["identifier"]
        .as_str()
        .is_some_and(|id| id.starts_with("com.apple.CoreSimulator.SimRuntime.iOS-"))
      && runtime.get("supportedArchitectures").is_none_or(|architectures| {
        architectures
          .as_array()
          .is_some_and(|values| values.iter().any(|value| value.as_str() == Some(arch)))
      })
  }))
}

fn node_command(root: &Path) -> Result<tokio::process::Command> {
  let bin = root.join("node/bin");
  let mut paths = vec![bin.clone()];
  paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
  let mut command = tokio::process::Command::new(bin.join("node"));
  command
    .env("PATH", std::env::join_paths(paths).map_err(backend_err)?)
    .env("APPIUM_HOME", root.join("home"))
    .env("npm_config_cache", root.join("npm-cache"))
    .current_dir(root);
  Ok(command)
}

async fn register_driver(root: &Path) -> Result<()> {
  let mut command = node_command(root)?;
  // Local registration links the already-built package, whose tarball omits the TypeScript build config.
  command.env("npm_config_ignore_scripts", "true");
  command
    .arg(root.join("node_modules/appium/index.js"))
    .args(["driver", "install", "--source", "local"])
    .arg(root.join("node_modules/appium-xcuitest-driver"));
  output(command, None, Some(Duration::from_mins(5))).await?;
  Ok(())
}

async fn npm<S: AsRef<std::ffi::OsStr>>(root: &Path, cwd: &Path, args: &[S]) -> Result<()> {
  let mut command = node_command(root)?;
  command
    .arg(root.join("node/lib/node_modules/npm/bin/npm-cli.js"))
    .arg("--prefix")
    .arg(cwd)
    .args(args)
    .args(["--no-audit", "--no-fund"])
    .current_dir(cwd);
  output(command, None, Some(Duration::from_mins(15))).await?;
  Ok(())
}

async fn verify_installation(root: &Path) -> Result<()> {
  let mut command = node_command(root)?;
  command.args([
    "--input-type=module",
    "-e",
    r"
import {createRequire} from 'node:module';
import {readFileSync} from 'node:fs';
import {dirname,join} from 'node:path';
const require=createRequire(join(process.cwd(),'node_modules/appium-xcuitest-driver/package.json'));
const pkg=require.resolve('appium-remote-debugger/package.json');
const source=readFileSync(join(dirname(pkg),'build/lib/rpc/rpc-client.js'),'utf8');
if (!source.includes('_pageTargetsBySenderId') || !source.includes('forwardDidClose')) {
  throw new Error('XCUITest did not resolve the patched Inspector dependency');
}
const navigationSource=readFileSync(join(dirname(pkg),'build/lib/mixins/navigate.js'),'utf8');
if (!navigationSource.includes('Page.navigate') || !navigationSource.includes('err.code !== -32601')) {
  throw new Error('XCUITest did not resolve the capability-based Safari navigation implementation');
}
const windowSource=readFileSync(join('node_modules','appium-xcuitest-driver','build/lib/commands/window.js'),'utf8');
if (!windowSource.includes('createNewWindow')) {
  throw new Error('XCUITest did not resolve the Safari window-creation implementation');
}
const simulatorPkg=require.resolve('appium-ios-simulator/package.json');
const simulatorSource=readFileSync(join(dirname(simulatorPkg),'build/lib/extensions/ui-client.js'),'utf8');
if (!simulatorSource.includes('runOpts.isHeadless && this.devicesSetPath')) {
  throw new Error('XCUITest did not resolve the isolated Simulator dependency');
}
const wdaPkg=require.resolve('appium-webdriveragent/package.json');
const wdaSource=readFileSync(join(dirname(wdaPkg),'build/lib/xcodebuild.js'),'utf8');
if (!wdaSource.includes('APPIUM_WDA_INHERIT_PROCESS_GROUP') ||
    !wdaSource.includes('start(this.detachProcess ? true : null)')) {
  throw new Error('XCUITest did not resolve the owned WebDriverAgent dependency');
}
for (const expected of process.argv.slice(1)) {
  const [name,version]=expected.split('@');
  const manifest=['appium','appium-xcuitest-driver'].includes(name)
    ? join('node_modules',name,'package.json') : require.resolve(name+'/package.json');
  if (JSON.parse(readFileSync(manifest,'utf8')).version!==version) {
    throw new Error('Unexpected installed version: '+name);
  }
}
",
  ]);
  command.args([
    format!("appium@{APPIUM_VERSION}"),
    format!("appium-xcuitest-driver@{XCUITEST_VERSION}"),
  ]);
  command.args(LIBRARIES.map(|(_, name, version)| format!("{name}@{version}")));
  output(command, None, Some(Duration::from_secs(30))).await?;
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn node_hosts_are_pinned_and_unsupported_hosts_are_rejected() {
    assert_eq!(node_archive("x86_64").unwrap().0, "x64");
    assert_eq!(node_archive("aarch64").unwrap().0, "arm64");
    assert!(matches!(node_archive("riscv64"), Err(FerriError::Unavailable { .. })));
  }

  #[test]
  fn commands_use_private_tools_and_extension_home() {
    let root = PathBuf::from("/tmp/sashoush ios setup");
    let command = node_command(&root).unwrap();
    let command = command.as_std();
    assert_eq!(command.get_program(), root.join("node/bin/node"));
    assert_eq!(command.get_current_dir(), Some(root.as_path()));
    let env: std::collections::BTreeMap<_, _> = command.get_envs().collect();
    assert_eq!(
      env[std::ffi::OsStr::new("APPIUM_HOME")],
      Some(root.join("home").as_os_str())
    );
    assert_eq!(
      std::env::split_paths(env[std::ffi::OsStr::new("PATH")].unwrap()).next(),
      Some(root.join("node/bin"))
    );
  }

  #[test]
  fn runtime_detection_requires_available_ios_for_the_host_architecture() {
    let mut runtime = serde_json::json!({
      "identifier":"com.apple.CoreSimulator.SimRuntime.iOS-26-2",
      "isAvailable":true, "supportedArchitectures":["arm64"]
    });
    let listing = |runtime| serde_json::json!({"runtimes":[runtime]});
    assert!(has_runtime(&listing(runtime.clone()), "aarch64").unwrap());
    assert!(!has_runtime(&listing(runtime.clone()), "x86_64").unwrap());
    runtime["isAvailable"] = false.into();
    assert!(!has_runtime(&listing(runtime.clone()), "aarch64").unwrap());
    runtime["isAvailable"] = true.into();
    runtime["identifier"] = "com.apple.CoreSimulator.SimRuntime.tvOS-26-2".into();
    assert!(!has_runtime(&listing(runtime), "aarch64").unwrap());
    assert!(!has_runtime(&serde_json::json!({"runtimes":[]}), "x86_64").unwrap());
    assert!(has_runtime(&serde_json::json!({}), "x86_64").is_err());
  }

  #[tokio::test]
  async fn cache_ignores_incomplete_attempts_and_other_revisions_without_changing_them() {
    let directory = tempfile::tempdir().unwrap();
    let incomplete = directory.path().join("current-incomplete");
    let old = directory.path().join("old-complete");
    std::fs::create_dir(&incomplete).unwrap();
    std::fs::write(incomplete.join("npm.log"), "interrupted installation").unwrap();
    std::fs::create_dir(&old).unwrap();
    std::fs::write(old.join("ready.json"), "{}").unwrap();
    assert_eq!(cached_installation(directory.path(), "current-").await.unwrap(), None);
    let complete = directory.path().join("current-complete");
    std::fs::create_dir(&complete).unwrap();
    std::fs::write(complete.join("ready.json"), "{}").unwrap();
    assert_eq!(
      cached_installation(directory.path(), "current-").await.unwrap(),
      Some(complete)
    );
    assert_eq!(
      std::fs::read_to_string(incomplete.join("npm.log")).unwrap(),
      "interrupted installation"
    );
    assert!(old.join("ready.json").is_file());
  }

  #[cfg(not(target_os = "macos"))]
  #[tokio::test]
  async fn unsupported_host_does_not_create_cache_or_download() {
    let temporary = tempfile::tempdir().unwrap();
    let cache = temporary.path().join("absent");
    let installer = BrowserInstaller::with_cache_dir(cache.clone());
    assert!(matches!(
      installer.install_ios(|_| {}).await,
      Err(FerriError::Unavailable { .. })
    ));
    assert!(!cache.exists());
  }
}
