//! `ferridriver_extensions`: what is loaded, and loading it again.

use rmcp::{ErrorData, handler::server::wrapper::Parameters, model::CallToolResult, tool, tool_router};
use serde::Deserialize;

use crate::server::McpServer;

#[derive(Debug, Default, Clone, Copy, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ExtensionsAction {
  // Report the live registry (default).
  #[default]
  List,
  // Re-resolve, re-bundle and re-install every configured extension, then report the new registry.
  Reload,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExtensionsParams {
  #[schemars(description = "Action: 'list' (default) or 'reload' from disk without losing browser sessions.")]
  pub action: Option<ExtensionsAction>,

  #[schemars(description = "Include full JSON inputSchema/outputSchema per tool (default: false).")]
  pub include_schema: Option<bool>,
}

pub(crate) const TOOL_NAME: &str = "ferridriver_extensions";

#[tool_router(router = extensions_router, vis = "pub")]
impl McpServer {
  #[tool(
    name = "ferridriver_extensions",
    title = "List or Reload Extensions",
    description = "List loaded extensions (tools, permissions, load errors) \
    or reload them from disk (`action: 'reload'`) in place without restarting the server or losing \
    browser sessions.",
    annotations(read_only_hint = false, open_world_hint = false)
  )]
  async fn ferridriver_extensions(
    &self,
    Parameters(p): Parameters<ExtensionsParams>,
    peer: rmcp::service::Peer<rmcp::RoleServer>,
  ) -> Result<CallToolResult, ErrorData> {
    let include_schema = p.include_schema.unwrap_or(false);
    let action = p.action.unwrap_or_default();

    let mut reloaded = None;
    if action == ExtensionsAction::Reload {
      let before: Vec<String> = self.promoted_tool_names();
      let (tools, dropped_vms) = self.reload_extensions().await;
      let after: Vec<String> = self.promoted_tool_names();
      // Only notify when the advertised set actually moved: a client that
      // re-lists on every notification should not be woken by a reload
      // that changed only a handler body.
      let mut notified = before != after;
      if notified && let Err(e) = peer.notify_tool_list_changed().await {
        // A dropped notification is precisely what leaves a client
        // calling a tool that no longer exists, so it is reported in the
        // result rather than swallowed.
        tracing::warn!(error = %e, "tools/list_changed notification failed");
        notified = false;
      }
      reloaded = Some(serde_json::json!({
        "tools": tools,
        "droppedSessionVms": dropped_vms,
        "toolListChanged": before != after,
        // False when the set moved but the notification could not be
        // delivered: the caller has to re-list rather than trust its copy.
        "toolListChangeNotified": notified,
        "added": after.iter().filter(|n| !before.contains(n)).collect::<Vec<_>>(),
        "removed": before.iter().filter(|n| !after.contains(n)).collect::<Vec<_>>(),
      }));
    }

    let json = self.render_extensions_report(include_schema, reloaded)?;
    Ok(self.ok_text(json))
  }
}

impl McpServer {
  /// What `ferridriver_extensions` answers.
  pub(crate) fn render_extensions_report(
    &self,
    include_schema: bool,
    reloaded: Option<serde_json::Value>,
  ) -> Result<String, ErrorData> {
    let loaded = self.extensions();
    let host = &loaded.host;
    let extensions: Vec<serde_json::Value> = host
      .extensions()
      .iter()
      .map(|extension| {
        let declaration = extension.program.declaration();
        let tools = host.tools().filter(|tool| tool.extension.name == extension.name);
        let tools: Vec<serde_json::Value> = tools
          .map(|tool| {
            let mut listed = serde_json::json!({ "name": tool.name(), "description": tool.declaration.description });
            if include_schema {
              listed["inputSchema"] = serde_json::json!(tool.declaration.input);
              listed["outputSchema"] = serde_json::json!(tool.declaration.output);
            }
            listed
          })
          .collect();
        serde_json::json!({
          "name": extension.name,
          "path": extension.path,
          "permissions": declaration.permissions,
          "tools": tools,
        })
      })
      .collect();
    let told = |problems: &[(String, String)], key: &str| -> Vec<serde_json::Value> {
      let problems = problems.iter();
      problems
        .map(|(source, message)| serde_json::json!({ "source": source, key: message }))
        .collect()
    };
    let mut payload = serde_json::json!({
      "count": host.tools().count(),
      "extensions": extensions,
      "errors": told(host.failures(), "error"),
      "warnings": told(&loaded.warnings, "warning"),
    });
    if let Some(reloaded) = reloaded {
      payload["reloaded"] = reloaded;
    }
    serde_json::to_string_pretty(&payload).map_err(|e| McpServer::err(format!("serialize extensions: {e}")))
  }
}
