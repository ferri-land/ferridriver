//! ferridriver's bundle front-end over `ferrijs-bundle`: the operator's
//! `[bundler]` options as the bundler's, the session module table as
//! the externals, and the disk cache where the operator said.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferrijs::js::CatchResultExt;
use ferrijs_bundle::{BundlerOptions, BytecodeCache};

use crate::error::ScriptError;

pub use ferrijs::source_map::{LazyMap, SourceMapper, resolve_source};
pub use ferrijs_bundle::{BundledSource, is_typescript_path, source_is_es_module};

/// One bundled+tree-shaken graph compiled to `QuickJS` bytecode, plus the
/// source map to translate bundled positions back to source.
pub type CompiledBundle = ferrijs::CompiledModule;

/// Operator-facing bundler options: the `[bundler]` section of the
/// unified config (shim aliases, inline virtual modules, and the module
/// resolution controls) plus the `[test].tsconfig` selection. Applied to
/// EVERY bundle ferridriver produces -- BDD step files, extensions,
/// `ferridriver run` scripts.
#[derive(Debug, Clone)]
pub struct BundlerEnv {
  /// `specifier -> absolute shim file path`. The shim is bundled and
  /// transpiled like any other source (so `.ts` works) and lands in the
  /// source map, which keeps the disk-cache freshness check covering it.
  pub alias: Vec<(String, PathBuf)>,
  /// `specifier -> inline ES-module source` (never touches the fs).
  pub virtual_modules: Vec<(String, String)>,
  /// Extra `exports`/`imports` condition names.
  pub conditions: Vec<String>,
  /// `package.json` fields consulted when no `exports` entry matches.
  pub main_fields: Vec<String>,
  /// `package.json` field paths holding a legacy path-remapping object.
  pub alias_fields: Vec<Vec<String>>,
  /// The tsconfig whose `paths` / `baseUrl` govern resolution. `None`
  /// leaves rolldown's per-module upward discovery in place.
  pub tsconfig: Option<PathBuf>,
  /// See `BundlerConfig::shim_missing_exports`.
  pub shim_missing_exports: bool,
}

impl Default for BundlerEnv {
  fn default() -> Self {
    Self::from_config(&ferridriver_config::BundlerConfig::default(), Path::new(""))
  }
}

impl BundlerEnv {
  /// Build from the unified config section, resolving relative alias
  /// targets against `base` (the config file's directory, or cwd).
  #[must_use]
  pub fn from_config(cfg: &ferridriver_config::BundlerConfig, base: &Path) -> Self {
    let alias = cfg
      .alias
      .iter()
      .map(|(spec, target)| {
        let p = Path::new(target);
        let abs = if p.is_absolute() { p.to_path_buf() } else { base.join(p) };
        (spec.clone(), abs)
      })
      .collect();
    let virtual_modules = cfg
      .virtual_modules
      .iter()
      .map(|(k, v)| (k.clone(), v.clone()))
      .collect();
    Self {
      alias,
      virtual_modules,
      conditions: cfg.conditions.clone(),
      main_fields: cfg.main_fields.clone(),
      alias_fields: cfg.alias_fields.clone(),
      tsconfig: None,
      shim_missing_exports: cfg.shim_missing_exports,
    }
  }

  /// Pin the tsconfig governing resolution, resolved against `base` when
  /// relative.
  #[must_use]
  pub fn with_tsconfig(mut self, tsconfig: Option<&str>, base: &Path) -> Self {
    self.tsconfig = tsconfig.map(|t| {
      let p = Path::new(t);
      if p.is_absolute() { p.to_path_buf() } else { base.join(p) }
    });
    self
  }

  /// Stable content fingerprint of everything here, folded into every
  /// bundle cache key so editing a mapping, a virtual module or a
  /// resolution control invalidates cached bytecode.
  #[must_use]
  pub fn fingerprint(&self) -> u64 {
    self.options().fingerprint()
  }

  /// The bundler's own options, with the package-provided specifiers as
  /// externals.
  fn options(&self) -> BundlerOptions {
    let externals = crate::bindings::native_modules::provided_externals();
    let shared_realm = !externals.is_empty() || MULTI_GRAPH_REALM.load(std::sync::atomic::Ordering::Acquire);
    BundlerOptions {
      alias: self.alias.clone(),
      virtual_modules: self.virtual_modules.clone(),
      conditions: self.conditions.clone(),
      main_fields: self.main_fields.clone(),
      alias_fields: self.alias_fields.clone(),
      tsconfig: self.tsconfig.clone(),
      externals,
      shim_missing_exports: self.shim_missing_exports,
      // Keep per-importer export pruning on for single-graph realms (so unused
      // barrel exports are skipped), and turn it off once extensions, providers,
      // or multiple script graphs share a realm: QuickJS links by module name,
      // so the first copy loaded serves every graph.
      prune_unused_exports: !shared_realm,
      external_exports: if self.shim_missing_exports {
        crate::bindings::native_modules::provided_export_names()
      } else {
        Vec::new()
      },
    }
  }
}

/// Set once the host knows multiple compiled graphs (extensions, providers,
/// or test + script bundles) will share a `QuickJS` realm.
static MULTI_GRAPH_REALM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Record that this process links more than one compiled module graph into a
/// single realm, disabling per-graph unused-export pruning.
pub fn mark_multi_graph_realm() {
  MULTI_GRAPH_REALM.store(true, std::sync::atomic::Ordering::Release);
}

/// Process-global bundler environment, installed once by the host (CLI /
/// MCP server) from the loaded config before any bundling happens. A
/// global (rather than a parameter threaded through every bundle entry
/// point) because the config is process-wide and the bundle paths are
/// reached from five call sites across three crates.
static BUNDLER_ENV: std::sync::RwLock<Option<Arc<BundlerEnv>>> = std::sync::RwLock::new(None);

pub fn set_bundler_env(env: BundlerEnv) {
  *BUNDLER_ENV.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::new(env));
}

pub(crate) fn bundler_env() -> Arc<BundlerEnv> {
  BUNDLER_ENV
    .read()
    .unwrap_or_else(std::sync::PoisonError::into_inner)
    .clone()
    .unwrap_or_default()
}

/// Resolve the explicit bytecode cache directory from env overrides:
/// `FERRIDRIVER_CACHE_DIR` takes precedence over `PLAYWRIGHT_TRANSFORM_CACHE_DIR`,
/// and empty values are ignored so they fall through.
fn resolve_cache_dir(
  ferridriver_cache_dir: Option<std::ffi::OsString>,
  playwright_transform_cache_dir: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
  ferridriver_cache_dir
    .filter(|v| !v.is_empty())
    .or_else(|| playwright_transform_cache_dir.filter(|v| !v.is_empty()))
    .map(|dir| PathBuf::from(dir).join("ferridriver"))
}

/// Where compiled bytecode is kept between processes:
/// `$FERRIDRIVER_CACHE_DIR/ferridriver`, else
/// `$PLAYWRIGHT_TRANSFORM_CACHE_DIR/ferridriver`, else the platform user
/// cache under `ferridriver`; nowhere when `FERRIDRIVER_NO_BYTECODE_CACHE`
/// is set.
#[must_use]
pub fn bytecode_cache() -> BytecodeCache {
  static CACHE: std::sync::OnceLock<BytecodeCache> = std::sync::OnceLock::new();
  CACHE
    .get_or_init(|| {
      if std::env::var_os("FERRIDRIVER_NO_BYTECODE_CACHE").is_some() {
        return BytecodeCache::disabled();
      }
      match resolve_cache_dir(
        std::env::var_os("FERRIDRIVER_CACHE_DIR"),
        std::env::var_os("PLAYWRIGHT_TRANSFORM_CACHE_DIR"),
      ) {
        Some(dir) => BytecodeCache::at(dir),
        None => BytecodeCache::for_app("ferridriver"),
      }
    })
    .clone()
}

/// The operator's options for the bundler of this process.
#[must_use]
pub fn bundler_options() -> BundlerOptions {
  bundler_env().options()
}

/// The bundler for this process: the operator's options over the
/// session module table, with the disk cache.
///
/// # Errors
///
/// When the module table cannot be built (an alias naming nothing).
pub fn bundler() -> Result<ferrijs_bundle::Bundler, ScriptError> {
  let registry = crate::bindings::native_modules::registry().map_err(ScriptError::internal)?;
  Ok(ferrijs_bundle::Bundler::new(
    bundler_env().options(),
    registry,
    bytecode_cache(),
  ))
}

/// [`bundler`] for a realm that serves the modules of `registry` and not a
/// session's: the operator's options, and nothing a package provides.
#[must_use]
pub fn bundler_over(registry: Arc<ferrijs::ModuleRegistry>) -> ferrijs_bundle::Bundler {
  let options = BundlerOptions {
    externals: Vec::new(),
    external_exports: Vec::new(),
    prune_unused_exports: true,
    ..bundler_env().options()
  };
  ferrijs_bundle::Bundler::new(options, registry, bytecode_cache())
}

/// rolldown-bundle + tree-shake + transpile the entry files (and their
/// `node_modules`/shared imports) into a single ESM module. Exposed for
/// diagnostics/tests; production uses [`bundle_and_compile`].
///
/// # Errors
///
/// When the module table cannot be built (an alias naming nothing) or
/// rolldown fails (a parse error, an import that does not resolve).
pub async fn bundle_source(entry_paths: &[PathBuf], cwd: &Path) -> Result<BundledSource, ScriptError> {
  bundler()?.bundle(entry_paths, cwd).await
}

/// Bundle the step entry files (TypeScript ok; `node_modules` and
/// shared utils resolved + tree-shaken) into one ESM module and compile
/// it to bytecode. Done once, before workers spawn.
///
/// # Errors
///
/// The same as [`bundle_and_compile_named`].
pub async fn bundle_and_compile(entry_paths: &[PathBuf], cwd: &Path) -> Result<CompiledBundle, ScriptError> {
  bundle_and_compile_named(entry_paths, cwd, "ferridriver-bdd-steps.js").await
}

/// [`bundle_and_compile`] with a caller-chosen bundle module name, so
/// error locations and stack frames carry a label matching the host
/// (e.g. `ferridriver-tests.js` for the test runner).
///
/// # Errors
///
/// Everything [`bundle_source`] fails on, plus a module that fails to
/// declare (an import the native loader cannot resolve) or to serialize.
pub async fn bundle_and_compile_named(
  entry_paths: &[PathBuf],
  cwd: &Path,
  module_name: &str,
) -> Result<CompiledBundle, ScriptError> {
  bundler()?.compile(entry_paths, cwd, module_name).await
}

/// Like [`bundle_and_compile`], enforcing that when `confine_root` is
/// `Some(root)`, neither the entry paths nor any transitive local file import
/// in the compiled module graph escapes `root`.
///
/// # Errors
///
/// Everything [`bundle_and_compile`] fails on, plus `PermissionDeniedError`
/// when any entry or transitive local import resolves outside `confine_root`.
pub async fn bundle_and_compile_confined(
  entry_paths: &[PathBuf],
  cwd: &Path,
  confine_root: Option<&Path>,
) -> Result<CompiledBundle, ScriptError> {
  bundle_and_compile_named_confined(entry_paths, cwd, "ferridriver-bdd-steps.js", confine_root).await
}

/// Like [`bundle_and_compile_named`], enforcing `confine_root` across all
/// entry paths and transitive local file imports in the compiled graph.
///
/// # Errors
///
/// Everything [`bundle_and_compile_named`] fails on, plus
/// `PermissionDeniedError` when any entry or transitive import resolves
/// outside `confine_root`.
pub async fn bundle_and_compile_named_confined(
  entry_paths: &[PathBuf],
  cwd: &Path,
  module_name: &str,
  confine_root: Option<&Path>,
) -> Result<CompiledBundle, ScriptError> {
  let canonical_root = confine_root.map(canonicalize_confine_root).transpose()?;
  if let Some(ref root) = canonical_root {
    for entry in entry_paths {
      verify_path_within_root(entry, root)?;
    }
  }
  let bundle = bundle_and_compile_named(entry_paths, cwd, module_name).await?;
  if let Some(ref root) = canonical_root {
    verify_bundle_confined(&bundle, cwd, root)?;
  }
  Ok(bundle)
}

/// Bundle and compile an inline ES module or TypeScript source string to
/// `QuickJS` bytecode (e.g. `import { http, mcp, ai, HttpResponse } from 'ferrimock'`
/// or inline TypeScript passed to `run_script(source: ...)`).
///
/// Uses a zero-I/O fast path when all imports are native/external modules;
/// falls back to the multi-file graph compiler rooted at `cwd` when the inline
/// source imports local files or `node_modules`. When `confine_root` is
/// `Some(root)`, transitive local file imports cannot escape `root`.
///
/// # Errors
///
/// Returns [`ScriptError`] on syntax, TypeScript transform, import resolution,
/// or `PermissionDeniedError` confinement failures.
pub async fn bundle_inline_source(
  source: &str,
  cwd: &Path,
  is_ts: bool,
  confine_root: Option<&Path>,
) -> Result<CompiledBundle, ScriptError> {
  let module_name = if is_ts { "<inline>.ts" } else { "<inline>.mjs" };

  // Fast zero-I/O path: transpile TypeScript (when requested) and declare via
  // the native external resolver without touching disk. Succeeds immediately
  // for all standalone inline scripts and `import ... from 'ferrimock'` /
  // `node:*` scripts.
  let (fast_code, fast_map) = if is_ts {
    let transpiled = ferrijs_bundle::transpile_ts_with_sourcemap(source, module_name)?;
    (transpiled.code, transpiled.source_map_json)
  } else {
    (source.to_string(), None)
  };

  let fast_needs_graph = source.contains("import.meta")
    || source.contains("__dirname")
    || source.contains("__filename")
    || source.contains("require(")
    || source.contains("module.exports")
    || source.contains("exports.");

  if !fast_needs_graph {
    match compile_bundled_source(&fast_code, module_name, fast_map.as_deref()).await {
      Ok(bundle) => return Ok(bundle),
      Err(err) => {
        // Only fall back to the multi-file graph compiler when the inline
        // source actually references imports/exports that might resolve on
        // disk under `cwd`; otherwise propagate the syntax error directly.
        if !source_may_have_local_imports(source) {
          return Err(err);
        }
      },
    }
  }

  let canonical_root = confine_root.map(canonicalize_confine_root).transpose()?;
  if let Some(ref root) = canonical_root {
    verify_path_within_root(cwd, root)?;
  }

  let ext = if is_ts { "ts" } else { "mjs" };
  let temp = TempInlineFile::create_in(cwd, ext, source)?;
  let registry = crate::bindings::native_modules::registry().map_err(ScriptError::internal)?;
  let uncached = ferrijs_bundle::Bundler::new(bundler_env().options(), registry, BytecodeCache::disabled());
  let bundle = uncached
    .compile(std::slice::from_ref(&temp.path), cwd, module_name)
    .await?;
  if let Some(ref root) = canonical_root {
    verify_bundle_confined(&bundle, cwd, root)?;
  }
  Ok(bundle)
}

fn source_may_have_local_imports(source: &str) -> bool {
  source.contains("import") || source.contains("from") || source.contains("require(")
}

fn canonicalize_confine_root(root: &Path) -> Result<PathBuf, ScriptError> {
  std::fs::canonicalize(root)
    .map_err(|e| ScriptError::internal(format!("cannot resolve script confine root '{}': {e}", root.display())))
}

fn verify_path_within_root(path: &Path, canonical_root: &Path) -> Result<(), ScriptError> {
  let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
  if !canonical.starts_with(canonical_root) {
    return Err(ScriptError::named(
      "PermissionDeniedError",
      format!(
        "import '{}' escapes confined script root '{}'",
        canonical.display(),
        canonical_root.display()
      ),
    ));
  }
  Ok(())
}

fn is_synthetic_module_id(id: &str) -> bool {
  id.starts_with("ferrijs-virtual:")
    || id == "__ferrijs_graph_entry__.js"
    || id == "<inline>.ts"
    || id == "<inline>.mjs"
}

fn verify_bundle_confined(bundle: &CompiledBundle, cwd: &Path, canonical_root: &Path) -> Result<(), ScriptError> {
  for src in bundle.source_map.sources() {
    if is_synthetic_module_id(&src) {
      continue;
    }
    let resolved = resolve_source(cwd, &src);
    verify_path_within_root(&resolved, canonical_root)?;
  }
  if let Some(graph) = &bundle.graph {
    for module in &graph.modules {
      if is_synthetic_module_id(&module.id) {
        continue;
      }
      let p = Path::new(&module.id);
      if p.is_absolute() || p.exists() {
        verify_path_within_root(p, canonical_root)?;
      }
    }
  }
  Ok(())
}

/// RAII temporary file inside `cwd` for multi-file inline bundling, removed
/// unconditionally on drop.
struct TempInlineFile {
  path: PathBuf,
}

impl TempInlineFile {
  fn create_in(dir: &Path, ext: &str, contents: &str) -> Result<Self, ScriptError> {
    use std::io::Write as _;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let pid = std::process::id();
    for _ in 0..32 {
      let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
      let candidate = dir.join(format!(".ferridriver-inline-{pid}-{seq}.{ext}"));
      match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&candidate)
      {
        Ok(mut file) => {
          if let Err(err) = file.write_all(contents.as_bytes()) {
            let _ = std::fs::remove_file(&candidate);
            return Err(ScriptError::internal(format!(
              "write inline bundle temp file {}: {err}",
              candidate.display()
            )));
          }
          return Ok(Self { path: candidate });
        },
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {},
        Err(err) => {
          return Err(ScriptError::internal(format!(
            "create inline bundle temp file in {}: {err}",
            dir.display()
          )));
        },
      }
    }
    Err(ScriptError::internal(format!(
      "exhausted inline bundle temp file names in {}",
      dir.display()
    )))
  }
}

impl Drop for TempInlineFile {
  fn drop(&mut self) {
    let _ = std::fs::remove_file(&self.path);
  }
}

/// Compile already-bundled ESM `code` to `QuickJS` bytecode.
///
/// Split out of [`bundle_and_compile_named`] because bundling and compiling
/// can happen in different processes: a session client bundles (its working
/// directory is the one relative imports resolve against) and the session host
/// compiles (its `QuickJS` build is the one that will load the bytecode), so
/// bytecode never crosses the wire between differently-built binaries.
///
/// # Errors
///
/// Returns [`ScriptError`] if the module fails to declare (a syntax error, or
/// an import the native loader cannot resolve) or to serialize.
pub async fn compile_bundled_source(
  code: &str,
  module_name: &str,
  source_map_json: Option<&str>,
) -> Result<CompiledBundle, ScriptError> {
  bundler()?.compile_source(code, module_name, source_map_json).await
}

/// Link + evaluate the bundled step module from precompiled bytecode in
/// the given session. Top-level `Given`/`When`/`Then` run here.
///
/// # Errors
///
/// The same as [`eval_bundle_with`].
pub async fn eval_bundle(vm: &ferrijs::VmHandle, bundle: &CompiledBundle) -> Result<(), ScriptError> {
  eval_bundle_with(vm, bundle, |_, _| Ok(())).await
}

/// [`eval_bundle`], plus a look at the evaluated module's namespace.
///
/// A host that consumes a module's EXPORTS rather than its
/// registrations -- a reporter module, whose default export is the
/// class to instantiate -- needs the namespace, which `eval_bundle`
/// drops. `after` runs on the VM loop with the namespace object, right
/// after the module's top level has settled.
///
/// # Errors
///
/// When the VM is gone, the module's top level throws, the tool bindings
/// it registered cannot be rebuilt, or `after` fails.
pub async fn eval_bundle_with<F>(vm: &ferrijs::VmHandle, bundle: &CompiledBundle, after: F) -> Result<(), ScriptError>
where
  F: for<'js> FnOnce(&ferrijs::js::Ctx<'js>, ferrijs::js::Object<'js>) -> Result<(), ScriptError> + Send + 'static,
{
  let bytecode = Arc::clone(&bundle.bytecode);
  let graph = bundle.graph.clone();
  let label = bundle.module_name.clone();
  let mapper = bundle.mapper();
  ferrijs::vm_with!(vm => |ctx| {
    if let Some(graph) = &graph {
      ferrijs::modules::stage_graph(&ctx, graph);
    }
    ferrijs::source_map::register_bundle(&ctx, mapper);
    let evaluated = ferrijs::eval_bytecode(&ctx, &bytecode, &label).await?;
    let namespace = match evaluated.namespace().catch(&ctx) {
      Ok(ns) => ns,
      Err(e) => return Err(ScriptError::from_caught(&ctx, e, &label)),
    };
    after(&ctx, namespace)
  })
  .await?
}

/// What a compiled bundle can say about a failure and about its inputs.
pub trait CompiledBundleExt {
  /// Render a [`ScriptError`] with every bundled-output position
  /// translated back to the original `.ts`/`.js` source: the primary
  /// `line:col`, the source snippet, and each stack frame.
  fn format_error(&self, e: &ScriptError) -> String;

  /// Rewrite `<bundle module>:LINE:COL` occurrences in a JS stack to the
  /// original source location via the source map.
  fn remap_stack(&self, stack: &str) -> String;

  /// Remap a `(file, line, col)` frame from either the entry chunk or any
  /// staged dependency module in the bundle's `ModuleGraph` back to its
  /// original source location.
  fn remap_frame(&self, file: &str, line: u32, col: u32) -> Option<(String, u32, u32)>;

  /// Every source file that went into this bundle (entry + transitive
  /// imports), resolved to absolute paths against `cwd`. Read from the
  /// source map's `sources`; synthetic (non-file) sources are skipped.
  fn source_files(&self, cwd: &Path) -> Vec<PathBuf>;
}

impl CompiledBundleExt for CompiledBundle {
  fn format_error(&self, e: &ScriptError) -> String {
    use std::fmt::Write as _;

    let mut m = e.message.clone();
    let stack = e.stack.as_deref().map(str::trim_end).filter(|stack| !stack.is_empty());
    // The stack begins with it.
    if let Some(line) = e.line.filter(|_| stack.is_none()) {
      let col = e.column.unwrap_or(1);
      if let Some((src, sl, sc)) = self.remap(line, col) {
        let _ = write!(m, " (at {src}:{sl}:{sc})");
      } else {
        let _ = write!(m, " (at {}:{line}:{col})", self.module_name);
      }
    }
    if let Some(snippet) = &e.source_snippet {
      m.push('\n');
      m.push_str(snippet);
    }
    // QuickJS does not expose `lineNumber` as an own property on a plain
    // `throw new Error(...)`; the location lives in the stack.
    if let Some(stack) = stack {
      m.push('\n');
      m.push_str(&self.remap_stack(stack));
    }
    m
  }

  fn remap_frame(&self, file: &str, line: u32, col: u32) -> Option<(String, u32, u32)> {
    if file.is_empty() || file == self.module_name {
      return self.remap(line, col);
    }
    if let Some(graph) = &self.graph
      && let Some(staged) = graph.get_module(file)
    {
      if staged.source_map.is_some() {
        return SourceMapper::new(staged.id.clone(), staged.source_map.clone()).remap(line, col);
      }
      // Plain `.js`/`.mjs` zero-transform modules have 1:1 coordinates with disk.
      return Some((staged.id.clone(), line, col));
    }
    None
  }

  fn remap_stack(&self, stack: &str) -> String {
    stack
      .split('\n')
      .map(|line| {
        let Some((file, l, c)) = ferrijs::source_map::innermost_frame(line) else {
          return line.to_string();
        };
        match self.remap_frame(&file, l, c) {
          Some((src, sl, sc)) => line.replace(&format!("{file}:{l}:{c}"), &format!("{src}:{sl}:{sc}")),
          None => line.to_string(),
        }
      })
      .collect::<Vec<_>>()
      .join("\n")
  }

  fn source_files(&self, cwd: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = self
      .source_map
      .sources()
      .iter()
      .map(|src| resolve_source(cwd, src))
      .collect();
    if let Some(graph) = &self.graph {
      for m in &graph.modules {
        let p = PathBuf::from(&m.id);
        if p.is_file() && !out.contains(&p) {
          out.push(p);
        }
      }
    }
    out
  }
}

/// A compiled bundle as the runner's [`ferridriver_test::host::SourceMap`]:
/// a position in the code `QuickJS` executed, answered as the file the
/// author wrote, resolved against the directory the bundle was built
/// from.
pub struct BundleSourceMap {
  bundle: Arc<CompiledBundle>,
  cwd: Arc<Path>,
}

impl BundleSourceMap {
  #[must_use]
  pub fn new(bundle: Arc<CompiledBundle>, cwd: Arc<Path>) -> Self {
    Self { bundle, cwd }
  }

  /// `stack` with every frame in the bundle rewritten to the absolute
  /// path, line and column of the source it came from, which is what a
  /// reporter's location and a code frame are read from.
  #[must_use]
  pub fn resolve_stack(&self, stack: &str) -> String {
    stack
      .split('\n')
      .map(|line| {
        let Some((file, l, c)) = ferrijs::source_map::innermost_frame(line) else {
          return line.to_string();
        };
        match ferridriver_test::host::SourceMap::remap_file(self, &file, l, c) {
          Some((src, sl, sc)) => line.replace(&format!("{file}:{l}:{c}"), &format!("{src}:{sl}:{sc}")),
          None => line.to_string(),
        }
      })
      .collect::<Vec<_>>()
      .join("\n")
  }
}

impl ferridriver_test::host::SourceMap for BundleSourceMap {
  fn remap(&self, line: u32, column: u32) -> Option<(String, u32, u32)> {
    let (src, src_line, src_col) = self.bundle.remap(line, column)?;
    Some((resolve_source(&self.cwd, &src).display().to_string(), src_line, src_col))
  }

  fn remap_file(&self, file: &str, line: u32, column: u32) -> Option<(String, u32, u32)> {
    let (src, src_line, src_col) = self.bundle.remap_frame(file, line, column)?;
    Some((resolve_source(&self.cwd, &src).display().to_string(), src_line, src_col))
  }
}

#[cfg(test)]
mod tests {
  use std::ffi::OsString;
  use std::path::PathBuf;

  use super::resolve_cache_dir;

  #[test]
  fn bytecode_cache_prefers_ferridriver_then_playwright_transform_cache_dir() {
    assert_eq!(
      resolve_cache_dir(Some(OsString::from("/fd-cache")), Some(OsString::from("/pw-cache"))),
      Some(PathBuf::from("/fd-cache/ferridriver"))
    );
    assert_eq!(
      resolve_cache_dir(None, Some(OsString::from("/pw-cache"))),
      Some(PathBuf::from("/pw-cache/ferridriver"))
    );
    assert_eq!(
      resolve_cache_dir(Some(OsString::new()), Some(OsString::from("/pw-cache"))),
      Some(PathBuf::from("/pw-cache/ferridriver"))
    );
    assert_eq!(resolve_cache_dir(None, None), None);
    assert_eq!(resolve_cache_dir(Some(OsString::new()), Some(OsString::new())), None);
  }

  #[tokio::test]
  async fn bundle_inline_source_supports_ferrimock_esm_and_inline_typescript() {
    use crate::engine::{RunContext, RunOptions, ScriptCaps, ScriptEngineConfig, Session};
    use crate::result::Outcome;
    use crate::vars::InMemoryVars;
    use std::sync::Arc;

    let tmp = tempfile::tempdir().expect("tempdir");
    let ctx = RunContext {
      vars: Arc::new(InMemoryVars::new()),
      script_root: tmp.path().to_path_buf(),
      artifacts: None,
      page: None,
      browser_context: None,
      request: None,
      browser: None,
      extensions: crate::Extensions::default(),
      caps: ScriptCaps::default(),
      session: Some("default:default".to_owned()),
    };
    let session = Session::create(ScriptEngineConfig::default(), &ctx)
      .await
      .expect("create session");

    // 1. Inline ESM importing ferrimock (zero-I/O fast path).
    let esm_bundle = super::bundle_inline_source(
      r"
        import { http, mcp, ai, HttpResponse } from 'ferrimock';
        export default {
          hasHttp: typeof http.get === 'function',
          hasMcp: typeof mcp.tool === 'function',
          hasAi: typeof ai.openai?.chat === 'function',
          hasResp: typeof HttpResponse.json === 'function',
        };
      ",
      tmp.path(),
      false,
      Some(tmp.path()),
    )
    .await
    .expect("bundle inline ferrimock ESM");
    let run_esm = session
      .execute_module(&esm_bundle, &[], RunOptions::default(), &ctx)
      .await;
    let Outcome::Ok { success } = run_esm.result.outcome else {
      panic!("expected Ok outcome, got {:?}", run_esm.result.outcome);
    };
    assert_eq!(
      success.value,
      serde_json::json!({ "hasHttp": true, "hasMcp": true, "hasAi": true, "hasResp": true })
    );

    // 2. Inline TypeScript with type annotations + ferrimock import.
    let ts_bundle = super::bundle_inline_source(
      r"
        import { http, HttpResponse } from 'ferrimock';
        interface Item { id: number; name: string }
        const item: Item = { id: 7, name: 'Ada' };
        export default { item, hasGet: typeof http.get === 'function', hasJson: typeof HttpResponse.json === 'function' };
      ",
      tmp.path(),
      true,
      Some(tmp.path()),
    )
    .await
    .expect("bundle inline TypeScript");
    let run_ts = session
      .execute_module(&ts_bundle, &[], RunOptions::default(), &ctx)
      .await;
    let Outcome::Ok { success: ts_ok } = run_ts.result.outcome else {
      panic!("expected Ok TS outcome, got {:?}", run_ts.result.outcome);
    };
    assert_eq!(
      ts_ok.value,
      serde_json::json!({ "item": { "id": 7, "name": "Ada" }, "hasGet": true, "hasJson": true })
    );

    session.close().await.expect("close session");
  }

  #[tokio::test]
  async fn bundle_confined_allows_in_root_imports_and_blocks_escapes() {
    let parent = tempfile::tempdir().expect("parent tempdir");
    let root = parent.path().join("scripts");
    tokio::fs::create_dir_all(&root).await.expect("create root");

    let helper_inside = root.join("helper.ts");
    tokio::fs::write(&helper_inside, "export const value: number = 42;\n")
      .await
      .expect("write inside helper");

    let secret_outside = parent.path().join("outside.ts");
    tokio::fs::write(&secret_outside, "export const secret: string = 'nope';\n")
      .await
      .expect("write outside helper");

    let good_entry = root.join("good.ts");
    tokio::fs::write(
      &good_entry,
      "import { value } from './helper.ts';\nexport default value;\n",
    )
    .await
    .expect("write good entry");

    let escape_entry = root.join("escape.ts");
    tokio::fs::write(
      &escape_entry,
      "import { secret } from '../outside.ts';\nexport default secret;\n",
    )
    .await
    .expect("write escape entry");

    // In-root local import succeeds for both file and inline bundling.
    super::bundle_and_compile_confined(std::slice::from_ref(&good_entry), &root, Some(&root))
      .await
      .expect("in-root file import must succeed");
    super::bundle_inline_source(
      "import { value } from './helper.ts';\nexport default value;\n",
      &root,
      true,
      Some(&root),
    )
    .await
    .expect("in-root inline import must succeed");

    // Transitive `../outside.ts` escape is rejected with PermissionDeniedError.
    let err_file = super::bundle_and_compile_confined(std::slice::from_ref(&escape_entry), &root, Some(&root))
      .await
      .expect_err("escape file import must fail");
    assert_eq!(err_file.name.as_deref(), Some("PermissionDeniedError"));

    let err_inline = super::bundle_inline_source(
      "import { secret } from '../outside.ts';\nexport default secret;\n",
      &root,
      true,
      Some(&root),
    )
    .await
    .expect_err("escape inline import must fail");
    assert_eq!(err_inline.name.as_deref(), Some("PermissionDeniedError"));
  }
}
