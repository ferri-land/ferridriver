//! An extension that runs.

use std::sync::Arc;
use std::time::Duration;

use ferrijs::js::{Ctx, Object, Value};
use ferrijs::{Cancel, JsResultExt as _, RunOptions, Runtime, ScriptError, value};
use serde_json::Value as Json;

use crate::declaration::Handler;
use crate::error::{Error, Result};
use crate::program::{Program, problems};
use crate::realm::{self, Plan};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

/// Longest a tool may go on once it was asked to stop, to clean up. One that takes
/// longer is halted, and its realm with it.
const GRACE: Duration = Duration::from_secs(1);

/// What comes with a call beside its input.
#[derive(Debug, Clone, Default)]
pub struct Calling {
  /// The page it is called on.
  pub page: Option<ferridriver::Page>,
  /// Stops it. The tool hears of that by its `signal`, as it does when its time is up.
  pub cancel: Option<Cancel>,
}

/// An extension with a realm of its own, which starts with the first call and
/// keeps what the extension keeps in it. One that ran out of time or memory is
/// replaced for the next.
#[derive(Debug)]
pub struct Instance {
  program: Program,
  plan: Plan,
  live: tokio::sync::Mutex<Option<Arc<Live>>>,
}

struct Live {
  realm: Runtime,
  handlers: Vec<Handler>,
}

impl std::fmt::Debug for Live {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Live").finish_non_exhaustive()
  }
}

/// What a tool made of its input.
enum Answer {
  Output(Json),
  Refused(String),
}

impl Instance {
  #[must_use]
  pub fn new(program: &Program) -> Self {
    let shared = &program.shared;
    Self {
      plan: Plan {
        extension: shared.declaration.name.clone(),
        root: shared.root.clone(),
        files: shared.declaration.permissions.files(),
        held: Arc::new(shared.declaration.permissions.clone()),
      },
      program: program.clone(),
      live: tokio::sync::Mutex::default(),
    }
  }

  async fn live(&self) -> Result<Arc<Live>> {
    let mut live = self.live.lock().await;
    if let Some(live) = live.as_ref().filter(|live| !live.realm.poisoned()) {
      return Ok(Arc::clone(live));
    }
    let shared = &self.program.shared;
    let (realm, definition) = self.plan.start(&shared.module).await?;
    if definition.declaration != shared.declaration {
      return Err(Error::Changed {
        extension: self.plan.extension.clone(),
      });
    }
    let started = Arc::new(Live {
      realm,
      handlers: definition.handlers,
    });
    *live = Some(Arc::clone(&started));
    Ok(started)
  }

  /// Call `tool` with `input`.
  ///
  /// # Errors
  ///
  /// When there is no such tool, the input is not what it takes, or it fails.
  pub async fn call(&self, tool: &str, input: Json, calling: &Calling) -> Result<Json> {
    let shared = &self.program.shared;
    let index = shared.declaration.tools.iter().position(|known| known.name == tool);
    let index = index.ok_or_else(|| Error::NoSuchTool {
      extension: self.plan.extension.clone(),
      tool: tool.to_owned(),
    })?;
    let refused = |message: String| Error::Input {
      tool: tool.to_owned(),
      message,
    };
    if let Some(problem) = shared.inputs[index]
      .as_ref()
      .and_then(|validator| problems(validator, &input))
    {
      return Err(refused(problem));
    }
    let live = self.live().await?;
    let handler = live.handlers[index].clone();
    let page = calling.page.clone().filter(|_| self.plan.held.page.is_some());
    let vm = live.realm.handle();
    let settings = shared.settings.clone();
    let timeout = shared.declaration.tools[index].timeout_ms;
    let cancel = calling.cancel.clone().unwrap_or_default();
    let options = RunOptions {
      timeout: Some(timeout.map_or(DEFAULT_TIMEOUT, Duration::from_millis)),
      grace: Some(GRACE),
      cancel: Some(cancel.clone()),
      ..RunOptions::default()
    };
    let run = live
      .realm
      .run(
        options,
        Box::new(move |ctx| {
          Box::pin(async move {
            let input = value::json_to_js(&ctx, &input).or_script_error(&ctx)?;
            let input = match &handler.validate {
              Some(validate) => match validated(&ctx, validate, input).await? {
                Ok(input) => input,
                Err(problem) => return Ok(Answer::Refused(problem)),
              },
              None => input,
            };
            let call = Object::new(ctx.clone()).or_script_error(&ctx)?;
            let filled = (|| {
              call.set("input", input)?;
              call.set("signal", cancel.signal(&ctx)?)?;
              call.set("settings", value::json_to_js(&ctx, &settings)?)?;
              realm::add_run(&ctx, &call)?;
              match page {
                Some(page) => ferridriver_script::bindings::install_page_on(&ctx, &call, page, vm),
                None => Ok(()),
              }
            })();
            filled.or_script_error(&ctx)?;
            let returned: Value<'_> = handler.run.call(&ctx, (call,)).or_script_error(&ctx)?;
            let returned = value::settle(&ctx, returned).await?;
            if returned.is_undefined() {
              return Ok(Answer::Output(Json::Null));
            }
            let output = value::value_to_json(&ctx, returned);
            output
              .map(Answer::Output)
              .ok_or_else(|| ScriptError::internal("what it returned cannot be told as JSON"))
          })
        }),
      )
      .await;
    match run.result {
      Ok(Answer::Output(output)) => match shared.outputs[index]
        .as_ref()
        .and_then(|schema| problems(schema, &output))
      {
        Some(message) => Err(Error::Output {
          tool: tool.to_owned(),
          message,
        }),
        None => Ok(output),
      },
      Ok(Answer::Refused(problem)) => Err(refused(problem)),
      Err(error) => Err(Error::Tool {
        tool: tool.to_owned(),
        error,
      }),
    }
  }
}

/// The input as a Standard Schema makes it, or what it finds wrong.
async fn validated<'js>(
  ctx: &Ctx<'js>,
  validate: &ferrijs::host::SendCallback,
  input: Value<'js>,
) -> std::result::Result<std::result::Result<Value<'js>, String>, ScriptError> {
  #[derive(serde::Deserialize)]
  struct Issue {
    message: String,
  }
  let result: Value<'js> = validate.call(ctx, (input,)).or_script_error(ctx)?;
  let result = value::settle(ctx, result).await?;
  let Some(result) = result.as_object() else {
    return Err(ScriptError::internal("the schema's `validate` answered with no result"));
  };
  let issues: Value<'js> = result.get("issues").or_script_error(ctx)?;
  if issues.is_undefined() || issues.is_null() {
    return result.get("value").or_script_error(ctx).map(Ok);
  }
  let issues: Vec<Issue> = value::serde_from_js(ctx, issues).or_script_error(ctx)?;
  let issues: Vec<String> = issues.into_iter().map(|issue| issue.message).collect();
  Ok(Err(issues.join("; ")))
}
