//! `tools`: what the loaded extensions offer, for a script to call.

use std::fmt;
use std::sync::Arc;

use ferrijs::js::{Class, Ctx, Function, Object, Opt, Promised, Value};
use futures::future::BoxFuture;

use crate::bindings::PageJs;
use crate::bindings::convert::throw_named;
use crate::error::ScriptError;

/// The session of a script that has none: a run of tests, or `ferridriver run`.
pub const SCRIPT_SESSION: &str = "script";

/// A call that a script makes of a tool.
#[derive(Debug)]
pub struct ToolCall {
  pub name: String,
  pub input: serde_json::Value,
  /// The page the script has.
  pub page: Option<ferridriver::Page>,
  /// The session it runs in, whose realm of the extension is the one called.
  pub session: String,
}

/// Whoever holds the extensions. Their tools run elsewhere, and only data goes
/// there and back.
pub trait ToolHost: Send + Sync + fmt::Debug {
  /// The name of every tool.
  fn names(&self) -> Vec<String>;

  fn call(&self, call: ToolCall) -> BoxFuture<'_, Result<serde_json::Value, ScriptError>>;
}

/// Put `tools` on the globals, a function for each.
pub(crate) fn install<'js>(
  ctx: &Ctx<'js>,
  host: Option<&Arc<dyn ToolHost>>,
  session: Option<&str>,
) -> ferrijs::js::Result<()> {
  let tools = Object::new(ctx.clone())?;
  for name in host.map_or_default(|host| host.names()) {
    let Some(host) = host.map(Arc::clone) else { continue };
    let session = session.unwrap_or(SCRIPT_SESSION).to_owned();
    let called = name.clone();
    let tool = Function::new(ctx.clone(), move |ctx: Ctx<'js>, input: Opt<Value<'js>>| {
      let (host, name, session) = (Arc::clone(&host), called.clone(), session.clone());
      Promised::from(async move { call(&ctx, host, name, session, input.0).await })
    })?;
    tool.set_name(&name)?;
    tools.set(name, tool)?;
  }
  ctx.globals().set("tools", tools)?;
  crate::bindings::runtime::mirror_global(ctx, "tools")
}

async fn call<'js>(
  ctx: &Ctx<'js>,
  host: Arc<dyn ToolHost>,
  name: String,
  session: String,
  input: Option<Value<'js>>,
) -> ferrijs::js::Result<Value<'js>> {
  let input = match input.filter(|input| !input.is_undefined()) {
    Some(input) => crate::engine::value_to_json(ctx, input)
      .ok_or_else(|| throw_named(ctx, "TypeError", format!("tools.{name}: its input is not JSON")))?,
    None => serde_json::json!({}),
  };
  let page: Value<'js> = ctx.globals().get("page")?;
  let page = Class::<PageJs>::from_value(&page)
    .ok()
    .map(|page| page.borrow().page().clone());
  let called = host.call(ToolCall {
    name,
    input,
    page,
    session,
  });
  match called.await {
    Ok(output) => crate::bindings::convert::json_to_js(ctx, &output),
    Err(error) => {
      let name = error.name.as_deref().unwrap_or("Error");
      Err(throw_named(ctx, name, error.message.clone()))
    },
  }
}
