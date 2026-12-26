use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use ferridriver_config::layer::{LoadOptions, resolve};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Request {
  cwd: PathBuf,
  explicit: Option<PathBuf>,
  user: Option<PathBuf>,
  machine: Option<PathBuf>,
  #[serde(default)]
  env: BTreeMap<String, String>,
  inherit: bool,
  #[serde(default)]
  defaults: Vec<(String, Value)>,
  module: Option<Value>,
}

pub(crate) fn run(root: &Path, request: Request) -> Result<Value> {
  let module_loader = request
    .module
    .map(|value| Arc::new(move |_: &Path| Ok(value.clone())) as ferridriver_config::layer::ModuleLoader);
  let resolved = resolve(&LoadOptions {
    explicit: request.explicit.map(|path| root.join(path)),
    cwd: root.join(request.cwd),
    user_config_dir: request.user.map(|path| root.join(path)),
    machine_config_dir: request.machine.map(|path| root.join(path)),
    env: request.env,
    inherit: request.inherit,
    extension_defaults: request.defaults,
    cache: ferridriver_config::layer::LayerCache::default(),
    module_loader,
    documents_only: false,
  })?;
  let config = &resolved.config;
  let mut effective = config.test.clone();
  effective.apply_use_options();
  let projects = config.test.run.projects.iter();
  let projects = projects.map(|project| config.test.merge_project(project));
  let projects = projects.collect::<std::result::Result<Vec<_>, _>>()?;
  Ok(json!({
    "config": config, "effective": effective,
    "settled": settled(&effective),
    "settledProjects": projects.iter().map(|project| settled(project)).collect::<Vec<_>>(),
    "layers": resolved.layers, "warnings": resolved.warnings,
    "provenance": resolved.provenance, "contributors": resolved.contributors,
    "origins": resolved.provenance.iter().map(|(key, origin)| (key.clone(), origin.describe())).collect::<BTreeMap<_, _>>(),
    "serverName": config.mcp.server_name(), "headless": config.mcp.headless(),
    "instructions": config.mcp.server_instructions("base"),
    "chromeArgs": config.mcp.chrome_args(), "extensions": config.named_extensions().iter().map(|extension| extension.spec.spec.clone()).collect::<Vec<_>>(),
    "extensionSpecs": config.named_extensions().iter().map(|named| json!({ "spec": named.spec.spec, "baseDir": named.spec.base_dir })).collect::<Vec<_>>(),
    "projects": projects,
    "mcpViewport": config.mcp.viewport(),
    "useViewportPresent": config.test.browser.use_options.viewport.is_some(),
  }))
}

/// What `use` and `[browser]` come to.
fn settled(config: &ferridriver_config::test::TestConfig) -> Value {
  let browser = &config.browser;
  json!({
    "browser": browser.browser, "backend": browser.backend, "channel": browser.channel,
    "headless": browser.headless, "instance": browser.instance, "baseURL": config.base_url,
    "trace": config.trace, "video": config.video, "screenshot": config.screenshot,
  })
}

pub(crate) fn contracts(modes: Vec<(String, u32)>) -> Value {
  use ferridriver_config::test::{TraceMode, VideoMode};
  let modes: Vec<Value> = modes
    .into_iter()
    .map(|(label, attempt)| {
      let trace = TraceMode::parse(&label).unwrap_or_default();
      let video = VideoMode::parse(&label).unwrap_or_default();
      json!({ "label": label, "attempt": attempt,
        "trace": trace, "video": video,
        "recordTrace": trace.should_record(attempt, false),
        "retainPass": trace.should_retain(false, attempt),
        "retainFail": trace.should_retain(true, attempt),
        "recordVideo": video.should_record(attempt),
        "eagerVideo": video.records_eagerly(attempt),
      })
    })
    .collect();
  json!({ "defaults": ferridriver_config::FerridriverConfig::default(),
    "parts": {
      "instance": ferridriver_config::browser::InstanceConfig::default(),
      "rust": ferridriver_config::test::RustConfig::default(),
      "webServer": ferridriver_config::test::WebServerConfig::default(),
    }, "modes": modes })
}

pub(crate) fn cached(root: &Path, path: &Path, updated: &str) -> Result<Value> {
  let file = root.join(path);
  let cache = ferridriver_config::layer::LayerCache::default();
  let first = cache.parse(&file, None)?;
  std::fs::write(&file, updated)?;
  let second = cache.parse(&file, None)?;
  let fresh = ferridriver_config::layer::LayerCache::default().parse(&file, None)?;
  Ok(json!({ "first": first, "second": second, "fresh": fresh }))
}
