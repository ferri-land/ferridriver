//! The realm of one extension.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ferridriver::secret_fill::ScopedSecretStore;
use ferridriver_script::bindings::net_policy::SessionFetch;
use ferridriver_script::sidecar::SidecarSpec;
use ferrijs::host::Saved;
use ferrijs::js::{Ctx, Object, Value};
use ferrijs::{
  CompiledModule, ConsoleEntry, ConsoleLevel, ConsoleOptions, JsResultExt as _, Limits, ModulePolicy, ModuleRegistry,
  RealmOptions, RunOptions, Runtime, ScriptError, VmCluster,
};

use crate::command::{self, Commands};
use crate::declaration::{self, Definition};
use crate::error::{Error, Result};
use crate::module::ExtensionModule;
use crate::permissions::{Permissions, policy};
use crate::secrets::{self, SecretFetch};

/// Longest a module may take to be evaluated.
const LOAD: Duration = Duration::from_secs(5);

/// Longest a callback may take that no call is waiting for, such as a timer's.
const TURN: Duration = Duration::from_secs(2);

const MEMORY: usize = 64 * 1024 * 1024;

/// Of the platform's own names, those that give no access to anything.
const GLOBALS: &[&str] = &[
  "AbortController",
  "AbortSignal",
  "Blob",
  "Buffer",
  "ByteLengthQueuingStrategy",
  "CompressionStream",
  "CountQueuingStrategy",
  "Crypto",
  "CryptoKey",
  "CustomEvent",
  "DOMException",
  "DecompressionStream",
  "ErrorEvent",
  "Event",
  "EventTarget",
  "File",
  "FormData",
  "Intl",
  "MessageChannel",
  "MessageEvent",
  "MessagePort",
  "ReadableByteStreamController",
  "ReadableStream",
  "ReadableStreamBYOBReader",
  "ReadableStreamBYOBRequest",
  "ReadableStreamDefaultController",
  "ReadableStreamDefaultReader",
  "SubtleCrypto",
  "TextDecoder",
  "TextDecoderStream",
  "TextEncoder",
  "TextEncoderStream",
  "TransformStream",
  "TransformStreamDefaultController",
  "URL",
  "URLPattern",
  "URLSearchParams",
  "WritableStream",
  "WritableStreamDefaultController",
  "WritableStreamDefaultWriter",
  "atob",
  "btoa",
  "clearImmediate",
  "clearInterval",
  "clearTimeout",
  "console",
  "crypto",
  "performance",
  "queueMicrotask",
  "reportError",
  "setImmediate",
  "setInterval",
  "setTimeout",
  "structuredClone",
];

const NET_GLOBALS: &[&str] = &["Headers", "Request", "Response", "WebSocket", "fetch"];

/// Node modules that compute and do nothing else.
const MODULES: &[&str] = &[
  "assert",
  "assert/strict",
  "buffer",
  "crypto",
  "events",
  "path",
  "path/posix",
  "path/win32",
  "punycode",
  "querystring",
  "stream",
  "stream/consumers",
  "stream/promises",
  "stream/web",
  "string_decoder",
  "timers",
  "timers/promises",
  "url",
  "util",
  "util/types",
  "zlib",
];

const FILE_MODULES: &[&str] = &["fs", "fs/promises"];

/// The modules an extension can be compiled against. More than it may use: what
/// it was not granted is refused by name when it is loaded.
pub(crate) fn registry() -> std::result::Result<Arc<ModuleRegistry>, String> {
  let mut registry = ModuleRegistry::with_std();
  registry.register(ferrijs::NativeModule::from_object::<ExtensionModule>([
    crate::module::SPECIFIER,
  ]))?;
  Ok(Arc::new(registry))
}

/// Threads for extensions alone. A native call that takes long cannot be
/// interrupted, and here it holds up another extension at worst, never the browser
/// or a test.
fn threads() -> std::result::Result<VmCluster, ScriptError> {
  static THREADS: std::sync::OnceLock<VmCluster> = std::sync::OnceLock::new();
  if let Some(threads) = THREADS.get() {
    return Ok(threads.clone());
  }
  let count = std::thread::available_parallelism().map_or(2, |cores| cores.get().clamp(2, 4));
  let made = VmCluster::new(count).map_err(|error| ScriptError::internal(format!("no threads: {error}")))?;
  Ok(THREADS.get_or_init(|| made).clone())
}

/// What of the host's an extension can be granted by name.
#[derive(Debug, Clone, Default)]
pub struct Resources {
  pub secrets: Arc<ScopedSecretStore>,
  pub sidecars: Vec<SidecarSpec>,
}

/// What a realm is made for.
#[derive(Debug)]
pub(crate) struct Plan {
  pub(crate) extension: String,
  pub(crate) resources: Resources,
  pub(crate) root: PathBuf,
  pub(crate) held: Arc<Permissions>,
  /// Whether the modules for files can be imported.
  pub(crate) files: bool,
}

impl Plan {
  /// A realm that has nothing, to find out what an extension asks for. With
  /// `files` the modules for them are there and refuse every one.
  pub(crate) fn bare(extension: &str, root: &Path, files: bool) -> Self {
    Self {
      extension: extension.to_owned(),
      resources: Resources::default(),
      root: root.to_path_buf(),
      held: Arc::default(),
      files,
    }
  }

  async fn build(&self) -> std::result::Result<Runtime, ScriptError> {
    let held = &self.held;
    let mut globals: Vec<String> = GLOBALS.iter().map(|name| (*name).to_owned()).collect();
    let mut modules: Vec<&str> = MODULES.to_vec();
    modules.push(crate::module::SPECIFIER);
    if self.files {
      modules.extend(FILE_MODULES);
    }
    let sidecars = self.resources.sidecars.iter();
    let surface = Surface {
      commands: (!held.run.is_empty()).then(|| (Arc::clone(held), self.root.clone())),
      secrets: secrets::handles(&held.secrets),
      sidecars: sidecars
        .filter(|sidecar| held.sidecars.contains(&sidecar.name))
        .cloned()
        .collect(),
      page: held.page.is_some(),
    };
    let mut builder = Runtime::builder()
      .limits(Limits {
        memory: MEMORY,
        timeout: Some(TURN),
        ..Limits::default()
      })
      .permissions(policy(held, &self.root).map_err(ScriptError::internal)?)
      .console(ConsoleOptions {
        sink: Some(Arc::new(Log {
          extension: self.extension.clone(),
        })),
        ..ConsoleOptions::default()
      })
      .modules(ModulePolicy::new(&self.root).builtins(modules).no_files())
      .without_process()
      .without_require()
      .without_napi()
      .extension(surface)
      .on_cluster(threads()?);
    if held.net.is_empty() {
      builder = builder.without_fetch();
    } else {
      globals.extend(NET_GLOBALS.iter().map(|name| (*name).to_owned()));
      let client = ferridriver::http_client::HttpClient::new(ferridriver::http_client::HttpClientOptions::default());
      let fetch = SessionFetch::new(Arc::new(client));
      let secrets = (Arc::clone(&self.resources.secrets), held.secrets.clone());
      builder = builder.fetch(Arc::new(SecretFetch::new(fetch, secrets.0, secrets.1)));
    }
    builder
      .realm(RealmOptions {
        eval: false,
        only_globals: Some(globals),
        ..RealmOptions::default()
      })
      .build()
      .await
  }

  /// Build the realm and evaluate `module` in it, for what it exports.
  pub(crate) async fn start(&self, module: &CompiledModule) -> Result<(Runtime, Definition)> {
    let failed = |error: ScriptError| Error::Load {
      extension: self.extension.clone(),
      error: module.remap_error(error),
    };
    let realm = self.build().await.map_err(failed)?;
    let options = RunOptions {
      timeout: Some(LOAD),
      ..RunOptions::default()
    };
    let compiled = module.clone();
    let read = realm
      .run(
        options,
        Box::new(move |ctx| {
          Box::pin(async move {
            let module = compiled.evaluate(&ctx).await?;
            let exported = module
              .namespace()
              .and_then(|namespace| namespace.get("default"))
              .or_script_error(&ctx)?;
            Ok(declaration::read(&ctx, &exported))
          })
        }),
      )
      .await;
    let definition = read.result.map_err(failed)?.map_err(|message| Error::Declaration {
      extension: self.extension.clone(),
      message,
    })?;
    Ok((realm, definition))
  }
}

/// What a realm has beside what ferrijs gives it.
struct Surface {
  commands: Option<(Arc<Permissions>, PathBuf)>,
  secrets: Vec<(String, String)>,
  sidecars: Vec<SidecarSpec>,
  page: bool,
}

/// What every call of an extension is given beside what it is about.
struct Granted {
  secrets: Vec<(String, String)>,
  sidecars: Option<Saved<Value<'static>>>,
}

impl ferrijs::Extension for Surface {
  fn name(&self) -> &'static str {
    "ferridriver-extension"
  }

  fn modules(&self, registry: &mut ModuleRegistry) -> std::result::Result<(), String> {
    registry.register(ferrijs::NativeModule::from_object::<ExtensionModule>([
      crate::module::SPECIFIER,
    ]))
  }

  fn install(&self, ctx: &Ctx<'_>) -> ferrijs::js::Result<()> {
    if let Some((permissions, root)) = &self.commands {
      ferrijs::host::set(
        ctx,
        Commands {
          permissions: Arc::clone(permissions),
          root: root.clone(),
        },
      );
    }
    if self.page {
      ferridriver_script::bindings::define_classes(ctx)?;
    }
    let sidecars = match self.sidecars.as_slice() {
      [] => None,
      granted => Some(ferridriver_script::bindings::sidecars::sidecars_of(ctx, granted)?),
    };
    ferrijs::host::set(
      ctx,
      Granted {
        secrets: self.secrets.clone(),
        sidecars: sidecars.map(|sidecars| Saved::save(ctx, sidecars)),
      },
    );
    Ok(())
  }
}

/// Put `run`, `secrets` and `sidecars` on what a function of the extension is
/// called with, as far as it was granted any.
pub(crate) fn add_granted<'js>(ctx: &Ctx<'js>, call: &Object<'js>) -> ferrijs::js::Result<()> {
  if ferrijs::host::with(ctx, |_: &mut Commands| ()).is_some() {
    let run = ferrijs::js::Function::new(ctx.clone(), ferrijs::js::Async(command::run))?;
    call.set("run", run.with_name("run")?)?;
  }
  let granted = ferrijs::host::with(ctx, |granted: &mut Granted| {
    (granted.secrets.clone(), granted.sidecars.clone())
  });
  let (handles, sidecars) = granted.unwrap_or_default();
  if !handles.is_empty() {
    let secrets = Object::new(ctx.clone())?;
    for (name, handle) in handles {
      secrets.set(name, handle)?;
    }
    call.set("secrets", secrets)?;
  }
  if let Some(sidecars) = sidecars {
    call.set("sidecars", sidecars.restore(ctx)?)?;
  }
  Ok(())
}

/// `console` of an extension, told as everything else ferridriver logs is.
#[derive(Debug)]
struct Log {
  extension: String,
}

impl ferrijs::ConsoleSink for Log {
  fn emit(&self, entry: &ConsoleEntry) {
    let extension = self.extension.as_str();
    let message = entry.message.as_str();
    match entry.level {
      ConsoleLevel::Error => tracing::error!(target: "ferridriver::extension", extension, "{message}"),
      ConsoleLevel::Warn => tracing::warn!(target: "ferridriver::extension", extension, "{message}"),
      ConsoleLevel::Debug => tracing::debug!(target: "ferridriver::extension", extension, "{message}"),
      _ => tracing::info!(target: "ferridriver::extension", extension, "{message}"),
    }
  }
}
