//! `McpServerConfig` impl for the unified config's `McpConfig` section.
//!
//! Type definitions live in `ferridriver-config`. This module wires those
//! types into the runtime `McpServerConfig` trait so the MCP server can be
//! driven directly from a `ferridriver.toml` file with no custom Rust code.

pub use ferridriver_config::browser::InstanceConfig;
pub use ferridriver_config::mcp::{
  AnnotationMode, DEFAULT_CACHE_TTL, DEFAULT_SERVER_NAME, DISCOVER_TCP_TIMEOUT, McpConfig, SandboxProfile, ServerConfig,
};

use crate::server::{DEFAULT_INSTRUCTIONS, McpServerConfig};
use ferridriver::state::ConnectMode;

impl McpServerConfig for McpConfig {
  fn chrome_args(&self) -> Vec<String> {
    McpConfig::chrome_args(self)
  }

  fn settle_timeout_ms(&self) -> u64 {
    self
      .server
      .settle_timeout
      .unwrap_or(crate::server::DEFAULT_SETTLE_TIMEOUT_MS)
  }

  fn instance_overrides(&self, instance: &str) -> Result<ferridriver::options::InstanceOverrides, String> {
    McpConfig::instance_overrides(self, instance)
  }

  fn instance_names(&self) -> Vec<String> {
    McpConfig::instance_names(self)
  }

  fn base_overrides(&self) -> ferridriver::options::InstanceOverrides {
    // A credentialed section proxy is reported by `instance_health` on
    // the first launch; the base plan just goes without it.
    McpConfig::base_overrides(self, "default").unwrap_or_default()
  }

  fn default_viewport(&self) -> Option<ferridriver::options::ViewportConfig> {
    let viewport = McpConfig::viewport(self)?;
    Some(ferridriver::options::ViewportConfig {
      width: viewport.width,
      height: viewport.height,
      ..Default::default()
    })
  }

  fn pages_fill_window(&self) -> bool {
    McpConfig::pages_fill_window(self)
  }

  /// A device name the registry lacks never gets here: loading the config
  /// refuses it.
  fn default_context_options(&self) -> Option<ferridriver::options::BrowserContextOptions> {
    McpConfig::context_options(self).ok().flatten()
  }

  fn resolve_instance(&self, instance: &str) -> Option<ConnectMode> {
    McpConfig::resolve_instance(self, instance)
  }

  fn instance_health(&self, instance: &str) -> Result<(), String> {
    McpConfig::instance_health(self, instance)
  }

  fn server_name(&self) -> &str {
    McpConfig::server_name(self)
  }

  fn server_instructions(&self) -> &str {
    McpConfig::server_instructions(self, DEFAULT_INSTRUCTIONS)
  }

  fn strict_sandbox(&self) -> bool {
    McpConfig::strict_sandbox(self)
  }

  fn remote_artifacts(&self) -> bool {
    McpConfig::remote_artifacts(self)
  }

  fn frame_untrusted(&self) -> bool {
    McpConfig::frame_untrusted(self)
  }

  fn browser_idle_timeout(&self) -> Option<std::time::Duration> {
    McpConfig::browser_idle_timeout(self)
  }

  fn navigation_policy(&self) -> Option<ferridriver::navigation_policy::NavigationPolicy> {
    McpConfig::navigation_policy(self)
  }

  fn confirm_consequential(&self) -> bool {
    McpConfig::confirm_consequential(self)
  }

  fn confirm_out_of_band_only(&self) -> bool {
    McpConfig::confirm_out_of_band_only(self)
  }

  fn annotate(&self) -> bool {
    McpServerConfig::annotation_mode(self).is_enabled()
  }

  fn annotation_mode(&self) -> AnnotationMode {
    self.annotate_mode.unwrap_or_else(|| match self.annotate {
      Some(true) => {
        if self.strict_sandbox() {
          AnnotationMode::Remote
        } else {
          AnnotationMode::Local
        }
      },
      Some(false) => AnnotationMode::Disabled,
      None => {
        if self.strict_sandbox() {
          AnnotationMode::Disabled
        } else {
          AnnotationMode::Local
        }
      },
    })
  }
}

/// The whole config document as the server's configuration.
///
/// `[mcp]` alone cannot answer for `[scripting]` and `[artifacts]`, which the
/// `run` and `test` hosts read too.
impl McpServerConfig for ferridriver_config::FerridriverConfig {
  fn script_root(&self) -> std::path::PathBuf {
    ferridriver_config::FerridriverConfig::script_root(self)
  }

  fn settle_timeout_ms(&self) -> u64 {
    self
      .mcp
      .server
      .settle_timeout
      .unwrap_or(crate::server::DEFAULT_SETTLE_TIMEOUT_MS)
  }

  fn artifacts_root(&self) -> std::path::PathBuf {
    ferridriver_config::FerridriverConfig::artifacts_root(self)
  }

  fn artifacts_max_bytes(&self) -> Option<u64> {
    self.artifacts.max_bytes
  }

  /// A secrets source that cannot be read is reported and treated as empty:
  /// the server has already started, and refusing every tool call is a worse
  /// answer than a logged failure the operator can act on. The CLI resolves
  /// the same config before starting and fails there instead.
  fn secrets(&self) -> ferridriver::response::Secrets {
    match self.secrets.resolve() {
      Ok(pairs) => ferridriver::response::Secrets::new(pairs),
      Err(e) => {
        tracing::error!(error = %e, "secrets unavailable; responses will NOT be redacted");
        ferridriver::response::Secrets::default()
      },
    }
  }

  fn scoped_secrets(&self) -> std::sync::Arc<ferridriver::secret_fill::ScopedSecretStore> {
    match self.secrets.resolve_scoped() {
      Ok(store) => std::sync::Arc::new(store),
      Err(e) => {
        tracing::error!(error = %e, "scoped secrets unavailable; secrets.fill store will be empty");
        std::sync::Arc::new(ferridriver::secret_fill::ScopedSecretStore::default())
      },
    }
  }

  fn script_engine_config(&self) -> ferridriver_script::ScriptEngineConfig {
    ferridriver_script::ScriptEngineConfig {
      secrets: McpServerConfig::secrets(self),
      artifacts_budget: self.artifacts.max_bytes.map(ferridriver::response::OutputBudget::new),
      ..Default::default()
    }
    .limited_by(&self.scripting.limits)
  }

  fn chrome_args(&self) -> Vec<String> {
    self.mcp.chrome_args()
  }

  fn instance_overrides(&self, instance: &str) -> Result<ferridriver::options::InstanceOverrides, String> {
    self.mcp.instance_overrides(instance)
  }

  fn instance_names(&self) -> Vec<String> {
    self.mcp.instance_names()
  }

  fn base_overrides(&self) -> ferridriver::options::InstanceOverrides {
    McpServerConfig::base_overrides(&*self.mcp)
  }

  fn default_viewport(&self) -> Option<ferridriver::options::ViewportConfig> {
    McpServerConfig::default_viewport(&*self.mcp)
  }

  fn pages_fill_window(&self) -> bool {
    self.mcp.pages_fill_window()
  }

  fn default_context_options(&self) -> Option<ferridriver::options::BrowserContextOptions> {
    let mut opts = McpServerConfig::default_context_options(&*self.mcp);
    if let Some(policy) = McpServerConfig::navigation_policy(self) {
      let bag = opts.get_or_insert_with(Default::default);
      if bag.navigation_policy.is_none() {
        bag.navigation_policy = Some(policy);
      }
    }
    opts
  }

  fn resolve_instance(&self, instance: &str) -> Option<ConnectMode> {
    self.mcp.resolve_instance(instance)
  }

  fn instance_health(&self, instance: &str) -> Result<(), String> {
    self.mcp.instance_health(instance)
  }

  fn server_name(&self) -> &str {
    self.mcp.server_name()
  }

  fn server_instructions(&self) -> &str {
    self.mcp.server_instructions(DEFAULT_INSTRUCTIONS)
  }

  fn strict_sandbox(&self) -> bool {
    self.mcp.strict_sandbox()
  }

  fn remote_artifacts(&self) -> bool {
    self.mcp.remote_artifacts()
  }

  fn frame_untrusted(&self) -> bool {
    self.mcp.frame_untrusted()
  }

  fn browser_idle_timeout(&self) -> Option<std::time::Duration> {
    self.mcp.browser_idle_timeout()
  }

  fn navigation_policy(&self) -> Option<ferridriver::navigation_policy::NavigationPolicy> {
    self.mcp.navigation_policy()
  }

  fn confirm_consequential(&self) -> bool {
    self.mcp.confirm_consequential()
  }

  fn confirm_out_of_band_only(&self) -> bool {
    self.mcp.confirm_out_of_band_only()
  }

  fn annotate(&self) -> bool {
    McpServerConfig::annotation_mode(self).is_enabled()
  }

  fn annotation_mode(&self) -> AnnotationMode {
    McpServerConfig::annotation_mode(&*self.mcp)
  }
}
