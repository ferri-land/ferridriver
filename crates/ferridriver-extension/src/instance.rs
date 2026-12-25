//! An extension that runs.

use std::sync::Arc;
use std::time::Duration;

use ferrijs::host::SendCallback;
use ferrijs::js::{Ctx, Object, Value};
use ferrijs::{Cancel, JsResultExt as _, RunOptions, Runtime, ScriptError, value};
use serde_json::Value as Json;

use crate::declaration::Handler;
use crate::error::{Error, Result};
use crate::program::{Program, problems};
use crate::realm::{self, Plan, Resources};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

/// Longest a hook may take, for what it was asked about waits.
const HOOK_TIMEOUT: Duration = Duration::from_secs(10);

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
  hooks: Vec<SendCallback>,
  reporters: Vec<SendCallback>,
  commands: Vec<Handler>,
}

impl std::fmt::Debug for Live {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Live").finish_non_exhaustive()
  }
}

/// A function of the extension and what it is called with.
struct Entry {
  /// The name `value` goes by.
  given: &'static str,
  value: Json,
  /// Given beside it, by its own name.
  also: Option<(&'static str, Json)>,
  handler: Handler,
  page: Option<ferridriver::Page>,
  timeout: Option<Duration>,
  cancel: Cancel,
}

/// What a tool made of its input.
enum Answer {
  Output(Json),
  Refused(String),
}

impl Instance {
  #[must_use]
  pub fn new(program: &Program) -> Self {
    Self::with(program, &Resources::default())
  }

  /// One that may be granted secrets and sidecars, out of `resources`.
  #[must_use]
  pub fn with(program: &Program, resources: &Resources) -> Self {
    let shared = &program.shared;
    Self {
      plan: Plan {
        extension: shared.declaration.name.clone(),
        resources: resources.clone(),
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
      hooks: definition.hooks,
      reporters: definition.reporters,
      commands: definition.commands,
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
    let run = self.enter(
      &live,
      Entry {
        given: "input",
        value: input,
        also: None,
        handler: live.handlers[index].clone(),
        page: calling.page.clone().filter(|_| self.plan.held.page.is_some()),
        timeout: Some(
          shared.declaration.tools[index]
            .timeout_ms
            .map_or(DEFAULT_TIMEOUT, Duration::from_millis),
        ),
        cancel: calling.cancel.clone().unwrap_or_default(),
      },
    );
    match run.await {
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
  /// Ask the hook at `index` of the declaration about `event`.
  pub(crate) async fn hook(&self, index: usize, event: Json) -> std::result::Result<Json, String> {
    let limit = self.program.shared.declaration.hooks[index].timeout_ms;
    let limit = limit.map_or(HOOK_TIMEOUT, Duration::from_millis);
    self
      .notify(("event", event), None, Some(limit), |live| {
        Handler::plain(&live.hooks[index])
      })
      .await
  }

  /// Tell the reporter at `index` of the declaration of `event`, with the options
  /// that the config has for it.
  pub(crate) async fn report(&self, index: usize, event: Json, options: Json) -> std::result::Result<Json, String> {
    self
      .notify(
        ("event", event),
        Some(("options", options)),
        Some(DEFAULT_TIMEOUT),
        |live| Handler::plain(&live.reporters[index]),
      )
      .await
  }

  /// Run the command at `index` of the declaration with its input and the words that
  /// were read as it, or with the words alone when it takes none.
  pub(crate) async fn command(
    &self,
    index: usize,
    (given, value): (&'static str, Json),
    also: Option<(&'static str, Json)>,
  ) -> std::result::Result<Json, String> {
    let shared = &self.program.shared;
    let validator = shared.commands[index].as_ref();
    if let Some(problem) = validator.and_then(|validator| problems(validator, &value)) {
      return Err(problem);
    }
    let limit = shared.declaration.commands[index].timeout_ms;
    let limit = limit.map(Duration::from_millis);
    self
      .notify((given, value), also, limit, |live| live.commands[index].clone())
      .await
  }

  async fn notify(
    &self,
    (given, value): (&'static str, Json),
    also: Option<(&'static str, Json)>,
    timeout: Option<Duration>,
    handler: impl FnOnce(&Live) -> Handler,
  ) -> std::result::Result<Json, String> {
    let live = self.live().await.map_err(|error| error.to_string())?;
    let entry = Entry {
      given,
      value,
      also,
      handler: handler(&live),
      page: None,
      timeout,
      cancel: Cancel::new(),
    };
    match self.enter(&live, entry).await {
      Ok(Answer::Output(answer)) => Ok(answer),
      Ok(Answer::Refused(problem)) => Err(problem),
      Err(error) => Err(crate::error::shown(&error)),
    }
  }

  /// Run a function of the extension.
  async fn enter(&self, live: &Live, entry: Entry) -> std::result::Result<Answer, ScriptError> {
    let vm = live.realm.handle();
    let settings = self.program.shared.settings.clone();
    let Entry {
      given,
      value: input,
      also,
      handler,
      page,
      timeout,
      cancel,
    } = entry;
    let options = RunOptions {
      timeout,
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
              call.set(given, input)?;
              if let Some((name, value)) = &also {
                call.set(*name, value::json_to_js(&ctx, value)?)?;
              }
              call.set("signal", cancel.signal(&ctx)?)?;
              call.set("settings", value::json_to_js(&ctx, &settings)?)?;
              realm::add_granted(&ctx, &call)?;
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
    run.result
  }
}

/// The input as a Standard Schema makes it, or what it finds wrong.
async fn validated<'js>(
  ctx: &Ctx<'js>,
  validate: &SendCallback,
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
