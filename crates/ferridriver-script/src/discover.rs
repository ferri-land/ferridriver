//! Which files are source, and which module an extension's path or package names.

use std::path::{Path, PathBuf};

use ferridriver_config::ExtensionSpec;

use crate::error::ScriptError;

/// Extensions rolldown can bundle as an ESM entry. Superset of what
/// either host accepted before: `.cts`/`.cjs`/`.tsx`/`.jsx`/`.mts`/
/// `.mjs` are all valid rolldown entries, so all hosts accept them.
pub const SOURCE_EXTENSIONS: &[&str] = &["js", "cjs", "mjs", "jsx", "ts", "cts", "mts", "tsx"];

/// True when `path` has a bundleable source extension.
#[must_use]
pub fn is_source_file(path: &Path) -> bool {
  path
    .extension()
    .and_then(|e| e.to_str())
    .is_some_and(|ext| SOURCE_EXTENSIONS.contains(&ext))
}

/// Recursively collect every source file under `dir` (sorted, stable).
/// A non-directory or unreadable entry yields an empty result rather
/// than an error — discovery is best-effort; the caller surfaces "no
/// files found" once, with context.
#[must_use]
pub fn walk_source_files(dir: &Path) -> Vec<PathBuf> {
  let mut out = Vec::new();
  walk_into(dir, &mut out);
  out.sort();
  out.dedup();
  out
}

/// The module of the extension that `spec` names: a file, a directory with a
/// `package.json`, or a package, whose entry is the one Node would import.
///
/// A path is relative to the directory of the config that names it, and a package is
/// looked for from there, so what a user's own config names is found whichever
/// project the process runs in.
///
/// # Errors
///
/// When there is no such module, or it is not an ES module.
pub fn resolve_extension(ExtensionSpec { spec, base_dir }: &ExtensionSpec) -> Result<PathBuf, ScriptError> {
  if !looks_like_path(spec) {
    return resolve_package_spec(base_dir, spec);
  }
  let path = tidy(&base_dir.join(spec));
  if path.is_dir() {
    return resolve_package(&path);
  }
  if !path.is_file() {
    return Err(ScriptError::internal(format!("{} does not exist", path.display())));
  }
  Ok(path)
}

fn looks_like_path(spec: &str) -> bool {
  spec.starts_with("./") || spec.starts_with("../") || spec.starts_with('/') || spec == "." || spec == ".."
}

/// Rewrite a joined path without its `.` segments, so a configured
/// `./src/a.ts` becomes `<pkg>/src/a.ts` rather than `<pkg>/./src/a.ts`.
///
/// Not cosmetic: an entry path carrying `/./` is handed to rolldown as
/// the bundle entry AND as its cwd, and the `sources` rolldown then emits
/// no longer resolve back to real files — which silently emptied the
/// transitive input set the bytecode caches use for freshness, so an
/// edited helper never invalidated the entry.
///
/// `..` is deliberately preserved: collapsing it lexically changes which
/// file the path names as soon as a symlink is involved. (`Path::
/// components` already skips interior `.`, so re-collecting is what
/// actually rewrites the string; a leading `.` survives as `CurDir` and
/// is dropped here.)
fn tidy(path: &Path) -> PathBuf {
  let cleaned: PathBuf = path
    .components()
    .filter(|c| !matches!(c, std::path::Component::CurDir))
    .collect();
  if cleaned.as_os_str().is_empty() {
    PathBuf::from(".")
  } else {
    cleaned
  }
}

fn resolve_package_spec(cwd: &Path, spec: &str) -> Result<PathBuf, ScriptError> {
  let (name, subpath) = split_package_spec(spec)?;
  for dir in cwd.ancestors() {
    let package = dir.join("node_modules").join(&name);
    if !package.is_dir() {
      continue;
    }
    let Some(subpath) = subpath else {
      return resolve_package(&package);
    };
    return resolve_subpath_entry(&package.join(subpath), package_type_module(&package))
      .map_err(|error| ScriptError::internal(format!("{spec}: {error}")));
  }
  Err(ScriptError::internal(format!(
    "the package `{spec}` is not in any node_modules from {}",
    cwd.display()
  )))
}

/// Read + parse a package's `package.json`.
fn read_package_json(pkg_dir: &Path) -> Result<serde_json::Value, ScriptError> {
  let pkg_json = pkg_dir.join("package.json");
  let raw = std::fs::read_to_string(&pkg_json)
    .map_err(|e| ScriptError::internal(format!("read {}: {e}", pkg_json.display())))?;
  serde_json::from_str(&raw).map_err(|e| ScriptError::internal(format!("parse {}: {e}", pkg_json.display())))
}

fn resolve_package(pkg_dir: &Path) -> Result<PathBuf, ScriptError> {
  let json = read_package_json(pkg_dir)?;
  let type_module = json.get("type").and_then(serde_json::Value::as_str) == Some("module");
  resolve_node_package_entry(pkg_dir, &json, type_module)
}

fn split_package_spec(spec: &str) -> Result<(String, Option<&str>), ScriptError> {
  if spec.starts_with('@') {
    let mut parts = spec.splitn(3, '/');
    let scope = parts.next().unwrap_or_default();
    let name = parts
      .next()
      .ok_or_else(|| ScriptError::internal(format!("invalid package specifier `{spec}`")))?;
    let pkg = format!("{scope}/{name}");
    Ok((pkg, parts.next()))
  } else {
    let mut parts = spec.splitn(2, '/');
    let pkg = parts.next().unwrap_or_default().to_string();
    Ok((pkg, parts.next()))
  }
}

fn resolve_subpath_entry(path: &Path, root_type_module: bool) -> Result<PathBuf, String> {
  if path.is_file() {
    return ensure_esm_entry(path, root_type_module).map(|()| path.to_path_buf());
  }
  for ext in ["mjs", "mts", "js", "ts"] {
    let p = path.with_extension(ext);
    if p.is_file() {
      return ensure_esm_entry(&p, root_type_module).map(|()| p);
    }
  }
  if path.is_dir() {
    let type_module = package_type_module(path) || root_type_module;
    for name in ["index.mjs", "index.mts", "index.ts", "index.js"] {
      let p = path.join(name);
      if p.is_file() {
        return ensure_esm_entry(&p, type_module).map(|()| p);
      }
    }
  }
  Err(format!("subpath {} is not an ESM source entry", path.display()))
}

/// Node's own single-entry chain.
fn resolve_node_package_entry(
  pkg_dir: &Path,
  json: &serde_json::Value,
  type_module: bool,
) -> Result<PathBuf, ScriptError> {
  if let Some(exports) = json.get("exports").and_then(select_root_export) {
    return entry_from_field(pkg_dir, exports, type_module, "exports");
  }
  if let Some(module) = json.get("module").and_then(serde_json::Value::as_str) {
    return entry_from_field(pkg_dir, module, type_module, "module");
  }
  if let Some(main) = json.get("main").and_then(serde_json::Value::as_str) {
    return entry_from_field(pkg_dir, main, type_module, "main");
  }

  for name in ["index.mjs", "index.mts", "index.ts", "index.js"] {
    let p = pkg_dir.join(name);
    if p.is_file() && ensure_esm_entry(&p, type_module).is_ok() {
      return Ok(p);
    }
  }

  Err(ScriptError::internal(format!(
    "package {} has no entry: give its package.json an ESM `exports`, `module` or `main`, or it an index",
    pkg_dir.display()
  )))
}

fn select_root_export(v: &serde_json::Value) -> Option<&str> {
  match v {
    serde_json::Value::String(s) => Some(s),
    serde_json::Value::Object(map) => {
      if let Some(root) = map.get(".") {
        return select_conditional_export(root);
      }
      select_conditional_export(v)
    },
    _ => None,
  }
}

fn select_conditional_export(v: &serde_json::Value) -> Option<&str> {
  match v {
    serde_json::Value::String(s) => Some(s),
    serde_json::Value::Object(map) => ["import", "default"]
      .iter()
      .find_map(|k| map.get(*k).and_then(select_conditional_export)),
    _ => None,
  }
}

fn entry_from_field(pkg_dir: &Path, rel: &str, type_module: bool, field: &str) -> Result<PathBuf, ScriptError> {
  let p = tidy(&pkg_dir.join(rel));
  ensure_esm_entry(&p, type_module)
    .map_err(|e| ScriptError::internal(format!("package {} {field}: {e}", pkg_dir.display())))?;
  Ok(p)
}

fn package_type_module(dir: &Path) -> bool {
  let pkg = dir.join("package.json");
  std::fs::read_to_string(pkg)
    .ok()
    .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
    .and_then(|v| v.get("type").and_then(serde_json::Value::as_str).map(str::to_string))
    .as_deref()
    == Some("module")
}

fn ensure_esm_entry(path: &Path, type_module: bool) -> Result<(), String> {
  if !path.is_file() {
    return Err(format!("{} does not exist", path.display()));
  }
  match path.extension().and_then(|e| e.to_str()) {
    Some("mjs" | "mts" | "ts" | "tsx" | "jsx") => Ok(()),
    Some("js") if type_module => Ok(()),
    Some("js") => Err(format!("{} is .js but package type is not \"module\"", path.display())),
    Some(other) => Err(format!("{} has unsupported extension .{other}", path.display())),
    None => Err(format!("{} has no extension", path.display())),
  }
}

fn walk_into(dir: &Path, out: &mut Vec<PathBuf>) {
  let Ok(rd) = std::fs::read_dir(dir) else { return };
  for entry in rd.flatten() {
    let p = entry.path();
    if p.is_dir() {
      walk_into(&p, out);
    } else if p.is_file() && is_source_file(&p) {
      out.push(p);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn accepts_the_full_source_set_rejects_others() {
    for ext in ["js", "cjs", "mjs", "jsx", "ts", "cts", "mts", "tsx"] {
      assert!(is_source_file(Path::new(&format!("a.{ext}"))), "{ext} should be source");
    }
    for ext in ["txt", "json", "map", ""] {
      assert!(
        !is_source_file(Path::new(&format!("a.{ext}"))),
        "{ext} must not be source"
      );
    }
  }

  #[test]
  fn walk_recurses_nested_directories() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();
    std::fs::create_dir_all(root.join("a/b")).unwrap();
    std::fs::write(root.join("top.ts"), "").unwrap();
    std::fs::write(root.join("a/mid.tsx"), "").unwrap();
    std::fs::write(root.join("a/b/deep.cts"), "").unwrap();
    std::fs::write(root.join("a/b/skip.txt"), "").unwrap();

    let found = walk_source_files(root);
    let names: Vec<_> = found
      .iter()
      .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
      .collect();
    assert_eq!(
      names,
      vec!["deep.cts", "mid.tsx", "top.ts"],
      "recursive + sorted, .txt excluded"
    );
  }

  fn resolve(spec: &str, base_dir: &Path) -> Result<PathBuf, String> {
    let spec = ExtensionSpec {
      spec: spec.to_owned(),
      base_dir: base_dir.to_path_buf(),
    };
    resolve_extension(&spec).map_err(|error| error.message)
  }

  fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }

  #[test]
  fn a_package_is_found_from_the_config_that_names_it() {
    let root = tempfile::tempdir().unwrap();
    let package = root.path().join("node_modules/@acme/ext");
    write(
      &package.join("package.json"),
      r#"{ "name": "@acme/ext", "type": "module", "exports": "./dist/index.js" }"#,
    );
    write(&package.join("dist/index.js"), "export default {};");
    write(&package.join("dist/login.js"), "export default {};");
    let below = root.path().join("suites/checkout");
    std::fs::create_dir_all(&below).unwrap();
    assert_eq!(resolve("@acme/ext", &below), Ok(package.join("dist/index.js")));
    assert_eq!(
      resolve("@acme/ext/dist/login", &below),
      Ok(package.join("dist/login.js"))
    );
    assert_eq!(
      resolve("./node_modules/@acme/ext", root.path()),
      Ok(package.join("dist/index.js"))
    );
    assert!(
      resolve("@acme/other", &below)
        .unwrap_err()
        .contains("not in any node_modules")
    );
  }

  #[test]
  fn what_is_no_es_module_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let package = root.path().join("node_modules/cjs");
    write(
      &package.join("package.json"),
      r#"{ "name": "cjs", "main": "./index.js" }"#,
    );
    write(&package.join("index.js"), "module.exports = {};");
    assert!(resolve("cjs", root.path()).unwrap_err().contains("not \"module\""));
    write(&root.path().join("empty/package.json"), r#"{ "name": "empty" }"#);
    assert!(resolve("./empty", root.path()).unwrap_err().contains("has no entry"));
    assert!(
      resolve("./gone.ts", root.path())
        .unwrap_err()
        .contains("does not exist")
    );
  }
}
