//! What ferridriver asks its extensions, and tells them.
//!
//! One that is asked to allow something can only refuse: whoever else has a say
//! keeps it, and one that fails or takes too long has refused.

use std::fmt;
use std::sync::Arc;

use ferridriver::action_gate::{ActionGate, ActionGateDecision, ActionGateFuture, ActionGateRequest};
use ferridriver::heal::{HealFuture, HealHook, HealResolution, LocatorFailureContext};
use ferridriver_config::ExtensionHook;
use serde::Deserialize;
use serde_json::{Value as Json, json};

use crate::host::{Extension, Host};

/// What a hook is asked about, for its filter.
#[derive(Clone, Copy)]
enum About<'a> {
  Tool(&'a str),
  Url(&'a str),
}

/// What a hook answers that may refuse. Nothing is a yes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Refusal {
  refuse: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Healed {
  selector: String,
  #[serde(default)]
  reason: Option<String>,
  #[serde(default)]
  confidence: Option<f64>,
}

impl Host {
  /// Whether any extension has `hook`.
  #[must_use]
  pub fn has_hook(&self, hook: ExtensionHook) -> bool {
    let mut declared = self
      .extensions()
      .iter()
      .flat_map(|known| &known.program.declaration().hooks);
    declared.any(|declared| declared.hook == hook)
  }

  /// The extensions to ask, in the order of the config.
  fn asked(&self, hook: ExtensionHook, about: About<'_>) -> Vec<(&Extension, usize)> {
    let mut asked = Vec::new();
    for extension in self.extensions() {
      let shared = &extension.program.shared;
      for (index, declared) in shared.declaration.hooks.iter().enumerate() {
        let filter = &declared.filter;
        let wanted = match about {
          About::Tool(name) => filter.tools.is_empty() || filter.tools.iter().any(|pattern| is_like(name, pattern)),
          About::Url(url) => {
            let urls = &shared.urls[index];
            urls.is_empty() || urls.iter().any(|pattern| pattern.matches(url))
          },
        };
        if declared.hook == hook && wanted {
          asked.push((extension, index));
        }
      }
    }
    asked
  }

  /// Ask in turn, up to the first that refuses.
  async fn allowed(
    &self,
    hook: ExtensionHook,
    about: About<'_>,
    session: &str,
    event: &Json,
  ) -> std::result::Result<(), String> {
    for (extension, index) in self.asked(hook, about) {
      let answer = self.instance(session, extension).hook(index, event.clone()).await;
      let refusal = match answer {
        Ok(Json::Null) => continue,
        Ok(answer) => match serde_json::from_value::<Refusal>(answer) {
          Ok(refusal) => refusal.refuse,
          Err(_) => format!("its `{}` hook answers nothing or `{{ refuse: why }}`", hook.name()),
        },
        Err(problem) => format!("its `{}` hook failed: {problem}", hook.name()),
      };
      return Err(format!("the extension `{}` refused: {refusal}", extension.name));
    }
    Ok(())
  }

  /// Whether a call of `tool` is of interest to a hook, before it or after.
  #[must_use]
  pub fn hears_of_tool(&self, tool: &str) -> bool {
    [ExtensionHook::ToolBefore, ExtensionHook::ToolAfter]
      .into_iter()
      .any(|hook| !self.asked(hook, About::Tool(tool)).is_empty())
  }

  /// Ask whether `tool` may be called with `input`.
  ///
  /// # Errors
  ///
  /// Who refused, and why.
  pub async fn before_tool(&self, session: &str, tool: &str, input: &Json) -> std::result::Result<(), String> {
    let event = json!({ "tool": tool, "input": input, "session": session });
    self
      .allowed(ExtensionHook::ToolBefore, About::Tool(tool), session, &event)
      .await
  }

  /// Tell that `tool` has ended.
  pub async fn after_tool(&self, session: &str, tool: &str, input: &Json, ok: bool, elapsed: std::time::Duration) {
    let elapsed = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    let event = json!({ "tool": tool, "input": input, "session": session, "ok": ok, "durationMs": elapsed });
    for (extension, index) in self.asked(ExtensionHook::ToolAfter, About::Tool(tool)) {
      if let Err(problem) = self.instance(session, extension).hook(index, event.clone()).await {
        tracing::warn!(extension = %extension.name, "its `tool:after` hook failed: {problem}");
      }
    }
  }

  async fn approve(&self, request: ActionGateRequest, session: Option<String>) -> ActionGateDecision {
    let session = session.or_else(|| request.session.clone()).unwrap_or_default();
    let event = match serde_json::to_value(&request) {
      Ok(event) => event,
      Err(error) => return ActionGateDecision::Deny(error.to_string()),
    };
    let about = About::Url(&request.url);
    match self.allowed(ExtensionHook::Approval, about, &session, &event).await {
      Ok(()) => ActionGateDecision::Allow,
      Err(refusal) => ActionGateDecision::Deny(refusal),
    }
  }

  async fn heal(&self, failed: LocatorFailureContext, session: Option<String>) -> Option<HealResolution> {
    let session = session.or_else(|| failed.session.clone()).unwrap_or_default();
    let event = serde_json::to_value(&failed).ok()?;
    for (extension, index) in self.asked(ExtensionHook::LocatorFailed, About::Url(&failed.page_url)) {
      let answer = match self.instance(&session, extension).hook(index, event.clone()).await {
        Ok(Json::Null) => continue,
        Ok(answer) => serde_json::from_value::<Healed>(answer).map_err(|error| error.to_string()),
        Err(problem) => Err(problem),
      };
      match answer {
        Ok(healed) => {
          return Some(HealResolution {
            selector: healed.selector,
            confidence: healed.confidence.unwrap_or(1.0),
            reason: healed
              .reason
              .unwrap_or_else(|| format!("the extension `{}` named it", extension.name)),
            deterministic: false,
          });
        },
        Err(problem) => {
          tracing::warn!(extension = %extension.name, "its `locator:failed` hook failed: {problem}");
        },
      }
    }
    None
  }
}

/// The hooks of whichever extensions are loaded when they are asked, for a browser
/// context to hold: a reload changes who answers, not what the context has.
#[derive(Clone)]
pub struct Hooks {
  loaded: Arc<dyn Fn() -> Arc<Host> + Send + Sync>,
  /// Whose realms answer. Without one, those of the session that asks.
  session: Option<String>,
}

impl Hooks {
  #[must_use]
  pub fn new(loaded: impl Fn() -> Arc<Host> + Send + Sync + 'static) -> Self {
    Self {
      loaded: Arc::new(loaded),
      session: None,
    }
  }

  /// Answer for a whole run in one realm of each extension, the one that scripts and
  /// tests call its tools in. A run makes a context for every test, and a realm for
  /// each would keep nothing from one to the next.
  #[must_use]
  pub fn of_a_run(mut self) -> Self {
    self.session = Some(ferridriver_script::SCRIPT_SESSION.to_owned());
    self
  }
}

impl fmt::Debug for Hooks {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_struct("Hooks").finish_non_exhaustive()
  }
}

async fn host_approves(host: Arc<Host>, request: ActionGateRequest, session: Option<String>) -> ActionGateDecision {
  host.approve(request, session).await
}

impl ActionGate for Hooks {
  fn evaluate(&self, request: ActionGateRequest) -> ActionGateFuture<'_> {
    let host = (self.loaded)();
    Box::pin(host_approves(host, request, self.session.clone()))
  }
}

impl HealHook for Hooks {
  fn on_locator_failed(&self, failed: LocatorFailureContext) -> HealFuture<'_> {
    let (host, session) = ((self.loaded)(), self.session.clone());
    Box::pin(async move { Box::pin(host.heal(failed, session)).await })
  }
}

/// Whether `name` is what `pattern` says, where `*` is anything.
fn is_like(name: &str, pattern: &str) -> bool {
  let Some((start, rest)) = pattern.split_once('*') else {
    return name == pattern;
  };
  let Some(name) = name.strip_prefix(start) else {
    return false;
  };
  let ends = name.char_indices().map(|(at, _)| at).chain([name.len()]);
  ends.filter_map(|at| name.get(at..)).any(|name| is_like(name, rest))
}

#[cfg(test)]
mod tests {
  use super::is_like;

  #[test]
  fn a_star_is_any_part_of_a_name() {
    for (name, pattern) in [
      ("navigate", "navigate"),
      ("navigate", "*"),
      ("acme_login", "acme_*"),
      ("acme_login", "*_login"),
      ("acme_login", "a*_l*n"),
    ] {
      assert!(is_like(name, pattern), "{name} {pattern}");
    }
    for (name, pattern) in [("navigate", "nav"), ("acme_login", "acme*x"), ("", "a*"), ("run", "")] {
      assert!(!is_like(name, pattern), "{name} {pattern}");
    }
  }
}
