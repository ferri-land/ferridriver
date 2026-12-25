//! The extensions of an [`McpServer`]: loading them, listing their tools and
//! calling them.

use super::McpServer;
use ferridriver_extension::{Host, Setup};
use rmcp::ErrorData;
use std::sync::Arc;

/// The loaded extensions and the list made from them, published together: a call
/// between two stores would see one without the other.
#[derive(Default)]
pub(crate) struct LoadedExtensions {
  pub host: Arc<Host>,
  /// Their entries in `tools/list`. The routes of a `ToolRouter` are fixed once it
  /// serves, and these change with a reload.
  pub promoted: Vec<rmcp::model::Tool>,
  /// Tools that are not listed, and why.
  pub warnings: Vec<(String, String)>,
}

impl McpServer {
  /// Load the configured extensions. One that fails is reported by
  /// `ferridriver_extensions` and in the log, and does not keep the server from
  /// starting.
  /// Installed ones load as `lock` has them, where there is such a file.
  pub async fn load_extensions(
    &mut self,
    configured: &[ferridriver_config::NamedExtension],
    lock: Option<std::path::PathBuf>,
  ) {
    self.extension_lock = lock;
    self.named_extensions = configured.to_vec();
    if !configured.is_empty() {
      self.load_configured_extensions().await;
    }
  }

  /// Load every extension again from disk. Browsers stay open; what the extensions
  /// held in memory is gone, and so is the script realm of every session, whose
  /// `tools` are the old ones.
  ///
  /// Returns how many tools there are and how many script realms were dropped.
  pub async fn reload_extensions(&self) -> (usize, usize) {
    // Of two at once, the one that read the older files could finish last.
    let _serial = self.reload_lock.lock().await;
    self.load_configured_extensions().await;
    let dropped = self.sessions.drop_all_vms().await;
    let count = self.extensions().host.tools().count();
    tracing::info!(tools = count, dropped_vms = dropped, "reloaded extensions");
    (count, dropped)
  }

  /// The extensions as they are now.
  pub(crate) fn extensions(&self) -> Arc<LoadedExtensions> {
    self.extension_registry.load_full()
  }

  async fn load_configured_extensions(&self) {
    let setup = Setup {
      strict: self.config.strict_sandbox(),
      resources: ferridriver_extension::Resources {
        secrets: Arc::clone(&self.scoped_secrets),
        sidecars: self.script_engine.config().sidecars.clone(),
      },
      lock: self.extension_lock.clone(),
    };
    let host = Host::load(&self.named_extensions, setup).await;
    for (extension, problem) in host.failures() {
      tracing::error!(extension = %extension, "extension not loaded: {problem}");
    }
    let mut promoted = Vec::new();
    let mut warnings = Vec::new();
    for tool in host.tools().map(|tool| advertised(&tool)) {
      if self.tool_router.has_route(&tool.name) {
        let problem = "a tool of ferridriver has this name, so the one of the extension is not listed";
        tracing::warn!(name = %tool.name, "{problem}");
        warnings.push((tool.name.to_string(), problem.to_owned()));
      } else {
        promoted.push(tool);
      }
    }
    self.extension_registry.store(Arc::new(LoadedExtensions {
      host: Arc::new(host),
      promoted,
      warnings,
    }));
    self.attach_hooks().await;
  }

  /// Have the contexts made from now on ask the extensions that want to be asked.
  /// Those contexts ask whichever extensions are loaded then, so this is done once
  /// for each kind of hook.
  async fn attach_hooks(&self) {
    use ferridriver_config::ExtensionHook;
    use std::sync::atomic::Ordering;

    let host = Arc::clone(&self.extensions().host);
    let newly =
      |hook, attached: &std::sync::atomic::AtomicBool| host.has_hook(hook) && !attached.swap(true, Ordering::AcqRel);
    let approves = newly(ExtensionHook::Approval, &self.attached_hooks.approval);
    let heals = newly(ExtensionHook::LocatorFailed, &self.attached_hooks.locator_failed);
    if !approves && !heals {
      return;
    }
    let registry = Arc::clone(&self.extension_registry);
    let hooks = Arc::new(ferridriver_extension::Hooks::new(move || {
      Arc::clone(&registry.load().host)
    }));
    let state = self.state.read().await;
    let mut defaults = state
      .context_defaults
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner);
    let defaults = defaults.get_or_insert_with(Default::default);
    if approves {
      let asked: Arc<dyn ferridriver::action_gate::ActionGate> = Arc::<ferridriver_extension::Hooks>::clone(&hooks);
      defaults.action_gate = Some(match defaults.action_gate.take() {
        Some(own) => Arc::new(ferridriver::action_gate::CompositeActionGate::new(own, asked)),
        None => asked,
      });
    }
    // Healing that the operator set up stays the only one.
    if heals && defaults.heal_hook.is_none() {
      defaults.heal_hook = Some(hooks);
    }
  }

  /// The listed tool of an extension called `name`, if there is one.
  pub(super) fn promoted_extension_tool(&self, name: &str) -> Option<rmcp::model::Tool> {
    self
      .extensions()
      .promoted
      .iter()
      .find(|tool| tool.name == name)
      .cloned()
  }

  /// The names of the extensions' tools, as they are listed.
  pub(crate) fn promoted_tool_names(&self) -> Vec<String> {
    let loaded = self.extensions();
    loaded.promoted.iter().map(|tool| tool.name.to_string()).collect()
  }

  /// Call a tool of an extension.
  ///
  /// # Errors
  ///
  /// When the browser of the session cannot be had.
  pub(super) async fn call_extension(
    &self,
    name: &str,
    mut input: serde_json::Value,
    asked_to_stop: &tokio_util::sync::CancellationToken,
  ) -> Result<rmcp::model::CallToolResult, ErrorData> {
    use rmcp::model::CallToolResult;

    let loaded = self.extensions();
    let Some(tool) = loaded.host.tool(name) else {
      return Err(Self::err(format!("no such tool: {name}")));
    };
    let session = input.get("session").and_then(serde_json::Value::as_str);
    let session = session.unwrap_or("default").to_owned();
    // The key is the server's own, unless the tool takes one by that name.
    let takes_session = tool.declaration.input.as_ref().is_some_and(|schema| {
      let properties = schema.get("properties");
      properties.is_some_and(|properties| properties.get("session").is_some())
    });
    if let Some(input) = input.as_object_mut().filter(|_| !takes_session) {
      input.remove("session");
    }

    let _guard = self.session_guard(&session).await;
    let page = match tool.extension.program.declaration().permissions.page {
      Some(_) => Some(Box::pin(self.page_and_context(&session)).await?.0),
      None => None,
    };
    let cancel = ferridriver_extension::Cancel::new();
    let calling = ferridriver_extension::Calling {
      page,
      cancel: Some(cancel.clone()),
    };
    let realms = self.state.session_key(&session).to_composite();
    let mut call = Box::pin(loaded.host.call(&realms, name, input, &calling));
    let answer = tokio::select! {
      answer = &mut call => answer,
      () = asked_to_stop.cancelled() => {
        cancel.cancel();
        call.await
      },
    };
    let mut output = match answer {
      Ok(output) => output,
      Err(error) => return Ok(CallToolResult::error(vec![self.text(error.to_string())])),
    };
    let text = match &output {
      serde_json::Value::String(text) => text.clone(),
      output => serde_json::to_string_pretty(output).map_err(|error| Self::err(format!("{name}: {error}")))?,
    };
    let mut result = CallToolResult::success(vec![self.text(text)]);
    if tool.declaration.output.as_ref().is_some_and(is_object_schema) {
      self.redact_json(&mut output);
      result.structured_content = Some(output);
    }
    Ok(result)
  }
}

/// A schema MCP can carry for a tool: one of an object.
fn is_object_schema(schema: &serde_json::Value) -> bool {
  schema.get("type").and_then(serde_json::Value::as_str) == Some("object")
}

fn advertised(tool: &ferridriver_extension::Tool<'_>) -> rmcp::model::Tool {
  let declared = tool.declaration;
  let object = |schema: Option<&serde_json::Value>| schema.and_then(serde_json::Value::as_object).cloned();
  let input = object(declared.input.as_ref()).unwrap_or_default();
  let mut listed = rmcp::model::Tool::new(
    tool.name(),
    declared.description.clone(),
    advertise_session(Arc::new(input)),
  );
  listed.title.clone_from(&declared.title);
  listed.output_schema = object(declared.output.as_ref().filter(|schema| is_object_schema(schema))).map(Arc::new);
  let hints = declared.hints;
  let mut annotations = rmcp::model::ToolAnnotations::default();
  annotations.read_only_hint = hints.read_only;
  annotations.destructive_hint = hints.destructive;
  annotations.idempotent_hint = hints.idempotent;
  annotations.open_world_hint = hints.open_world;
  listed.annotations = Some(annotations);
  listed
}

/// Declare the reserved `session` routing key on a promoted tool's advertised
/// schema, so the browser it acts in is selectable from `tools/list` rather
/// than only from reading the dispatch. An extension that declares its own
/// `session` keeps it.
fn advertise_session(
  schema: Arc<serde_json::Map<String, serde_json::Value>>,
) -> Arc<serde_json::Map<String, serde_json::Value>> {
  let Some(session) = crate::params::session_property_schema() else {
    return schema;
  };
  let mut out = (*schema).clone();
  {
    let properties = out
      .entry("properties")
      .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    match properties.as_object_mut() {
      Some(properties) if !properties.contains_key("session") => {
        properties.insert("session".to_string(), session);
      },
      // Already declared, or a `properties` this cannot extend: leave it be.
      _ => return schema,
    }
  }
  out
    .entry("type")
    .or_insert_with(|| serde_json::Value::String("object".to_string()));
  Arc::new(out)
}
