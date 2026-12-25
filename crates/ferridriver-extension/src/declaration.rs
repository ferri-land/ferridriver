//! What an extension says about itself.

use ferrijs::host::SendCallback;
use ferrijs::js::{Ctx, Function, Object, Value};
use ferrijs::{JsResultExt as _, value};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use std::collections::BTreeMap;

use ferridriver_config::{ExtensionHook, is_extension_name};

use crate::permissions::Permissions;

/// An extension's default export, without what only the realm it came from can run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Declaration {
  pub name: String,
  #[serde(default)]
  pub permissions: Permissions,
  /// JSON Schema of the settings it takes.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub settings: Option<Json>,
  #[serde(default)]
  pub tools: Vec<ToolDeclaration>,
  #[serde(default)]
  pub hooks: Vec<HookDeclaration>,
  /// What it reports a run of tests to, by name.
  #[serde(default)]
  pub reporters: Vec<ReporterDeclaration>,
  /// What it adds to the command line.
  #[serde(default)]
  pub commands: Vec<CommandDeclaration>,
  /// Defaults for the config, below everything a user has set.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub config: Option<Json>,
  /// Its module that runs beside the tests, relative to its own.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub test: Option<String>,
  /// The import specifiers it answers beside the tests, each with its module.
  #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
  pub modules: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReporterDeclaration {
  pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDeclaration {
  pub name: String,
  pub description: String,
  /// JSON Schema of an object. The words of the command line are read by it. Without
  /// one it is given the words.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub input: Option<Json>,
  /// Without one it may take as long as it likes.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookDeclaration {
  pub hook: ExtensionHook,
  #[serde(default)]
  pub filter: HookFilter,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub timeout_ms: Option<u64>,
}

/// What a hook is asked about. Checked before the extension is entered, so what
/// does not match costs nothing.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct HookFilter {
  /// Names of tools, where `*` is any part of one.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub tools: Vec<String>,
  /// Globs of URLs, as `page.route` takes them.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub urls: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDeclaration {
  pub name: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub title: Option<String>,
  pub description: String,
  /// JSON Schema of the input. Without one the tool takes nothing.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub input: Option<Json>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub output: Option<Json>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub timeout_ms: Option<u64>,
  #[serde(default)]
  pub hints: ToolHints,
}

/// What an agent may assume of a tool before it calls it. Nothing checks these.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolHints {
  /// It changes nothing.
  pub read_only: Option<bool>,
  /// It may remove or overwrite something.
  pub destructive: Option<bool>,
  /// Calling it again with the same input changes nothing more.
  pub idempotent: Option<bool>,
  /// It reaches beyond what ferridriver has open.
  pub open_world: Option<bool>,
}

/// What runs a tool, in the realm the definition was read in.
#[derive(Clone)]
pub(crate) struct Handler {
  pub(crate) run: SendCallback,
  /// `validate` of a Standard Schema, whose defaults and transforms the tool
  /// expects to have been applied.
  pub(crate) validate: Option<SendCallback>,
}

impl Handler {
  /// One that is given what it is as it is.
  pub(crate) fn plain(run: &SendCallback) -> Self {
    Self {
      run: run.clone(),
      validate: None,
    }
  }
}

pub(crate) struct Definition {
  pub(crate) declaration: Declaration,
  /// In the order of the declaration's tools.
  pub(crate) handlers: Vec<Handler>,
  /// In the order of the declaration's hooks.
  pub(crate) hooks: Vec<SendCallback>,
  pub(crate) reporters: Vec<SendCallback>,
  pub(crate) commands: Vec<Handler>,
}

type Read<T> = Result<T, String>;

const EXTENSION_KEYS: &[&str] = &[
  "name",
  "permissions",
  "settings",
  "tools",
  "hooks",
  "reporters",
  "commands",
  "config",
  "test",
  "modules",
];
const TOOL_KEYS: &[&str] = &["title", "description", "input", "output", "timeoutMs", "hints", "run"];

/// Read a definition, or say what is wrong with it.
pub(crate) fn read<'js>(ctx: &Ctx<'js>, exported: &Value<'js>) -> Read<Definition> {
  let definition = exported
    .as_object()
    .filter(|object| !object.is_function())
    .ok_or("its default export has to be what `defineExtension({ ... })` returns")?;
  known(ctx, definition, EXTENSION_KEYS, "defineExtension")?;

  let name: String = required(ctx, definition, "name", "a string")?;
  if !is_extension_name(&name) {
    return Err(format!(
      "its name has to be lower-case letters, digits and dashes, not `{name}`"
    ));
  }
  let mut permissions: Permissions = match present(ctx, definition, "permissions")? {
    Some(permissions) => {
      value::serde_from_js(ctx, permissions).map_err(|error| format!("permissions: {}", thrown(ctx, error)))?
    },
    None => Permissions::default(),
  };
  let settings = match present(ctx, definition, "settings")? {
    Some(schema) => Some(Schema::read(ctx, &schema, "settings", Side::Input)?.json),
    None => None,
  };
  let (tools, handlers) = read_tools(ctx, definition)?;
  if !permissions.hooks.is_empty() || permissions.test {
    return Err("permissions: `hooks` and `test` are asked for by having them, not here".into());
  }
  let (hooks, called) = read_hooks(ctx, definition)?;
  permissions.hooks = hooks.iter().map(|hook| hook.hook).collect();
  let mut reporters = Vec::new();
  let mut reported = Vec::new();
  for (name, reporter) in listed_under(ctx, definition, "reporters")? {
    let place = format!("reporters.{name}");
    known(ctx, &reporter, &["run"], &place)?;
    reported.push(run_of(ctx, &reporter, &place)?);
    reporters.push(ReporterDeclaration { name });
  }
  let (commands, commanded) = read_commands(ctx, definition)?;
  let config: Option<Json> = match present(ctx, definition, "config")? {
    Some(config) => Some(value::serde_from_js(ctx, config).map_err(|error| format!("config: {}", thrown(ctx, error)))?),
    None => None,
  };
  if config.as_ref().is_some_and(|config| !config.is_object()) {
    return Err("config: expected an object, as a config file holds".into());
  }
  let test: Option<String> = optional(ctx, definition, "test", "the path of a module")?;
  let modules: BTreeMap<String, String> = match present(ctx, definition, "modules")? {
    Some(modules) => value::serde_from_js(ctx, modules)
      .map_err(|_| "modules: expected the path of a module for each import specifier".to_owned())?,
    None => BTreeMap::new(),
  };
  permissions.test = test.is_some() || !modules.is_empty();
  let declaration = Declaration {
    name,
    permissions,
    settings,
    tools,
    hooks,
    reporters,
    commands,
    config,
    test,
    modules,
  };
  Ok(Definition {
    declaration,
    handlers,
    hooks: called,
    reporters: reported,
    commands: commanded,
  })
}

fn read_commands<'js>(ctx: &Ctx<'js>, definition: &Object<'js>) -> Read<(Vec<CommandDeclaration>, Vec<Handler>)> {
  let mut commands = Vec::new();
  let mut handlers = Vec::new();
  for (name, command) in listed_under(ctx, definition, "commands")? {
    let place = format!("commands.{name}");
    let within = |message: String| format!("{place}: {message}");
    known(ctx, &command, &["description", "input", "timeoutMs", "run"], &place)?;
    let input = present(ctx, &command, "input").map_err(within)?;
    let input = input.map(|given| Schema::read(ctx, &given, &format!("{place}.input"), Side::Input));
    let input = input.transpose()?;
    let validate = input.as_ref().and_then(|schema| schema.validate.clone());
    let validate = validate.map(|validate| SendCallback::save(ctx, validate));
    handlers.push(Handler {
      run: run_of(ctx, &command, &place)?,
      validate: validate.transpose().map_err(|error| within(thrown(ctx, error)))?,
    });
    commands.push(CommandDeclaration {
      description: required(ctx, &command, "description", "a string").map_err(within)?,
      timeout_ms: optional(ctx, &command, "timeoutMs", "a whole number of milliseconds").map_err(within)?,
      input: input.map(|schema| schema.json),
      name,
    });
  }
  Ok((commands, handlers))
}

/// The objects under `key`, by name.
fn listed_under<'js>(ctx: &Ctx<'js>, definition: &Object<'js>, key: &str) -> Read<Vec<(String, Object<'js>)>> {
  let Some(listed) = present(ctx, definition, key)? else {
    return Ok(Vec::new());
  };
  let listed = listed
    .as_object()
    .ok_or_else(|| format!("{key}: expected an object of them by name"))?;
  let mut found = Vec::new();
  for name in listed.keys::<String>() {
    let name = name.map_err(|error| thrown(ctx, error))?;
    if !is_extension_name(&name) {
      return Err(format!("{key}.{name}: a name is lower-case letters, digits and dashes"));
    }
    let given: Value<'js> = listed.get(name.as_str()).map_err(|error| thrown(ctx, error))?;
    let given = given.into_object().filter(|given| !given.is_function());
    let given = given.ok_or_else(|| format!("{key}.{name}: expected `{{ run }}`"))?;
    found.push((name, given));
  }
  Ok(found)
}

fn run_of<'js>(ctx: &Ctx<'js>, given: &Object<'js>, place: &str) -> Read<SendCallback> {
  let run: Function<'js> =
    required(ctx, given, "run", "a function").map_err(|message| format!("{place}: {message}"))?;
  SendCallback::save(ctx, run).map_err(|error| format!("{place}: {}", thrown(ctx, error)))
}

fn read_hook<'js>(ctx: &Ctx<'js>, hooks: &Object<'js>, name: &str) -> Read<(HookDeclaration, SendCallback)> {
  let known_hooks = || ExtensionHook::ALL.map(ExtensionHook::name).join(", ");
  let hook = ExtensionHook::ALL.into_iter().find(|hook| hook.name() == name);
  let hook = hook.ok_or_else(|| format!("there is no such hook; there are {}", known_hooks()))?;
  let given: Value<'js> = hooks.get(name).map_err(|error| thrown(ctx, error))?;
  let given = given
    .as_object()
    .filter(|given| !given.is_function())
    .ok_or("expected `{ run }`")?;
  known(ctx, given, &["filter", "timeoutMs", "run"], "it")?;
  let filter = match present(ctx, given, "filter")? {
    Some(filter) => value::serde_from_js(ctx, filter).map_err(|error| format!("filter: {}", thrown(ctx, error)))?,
    None => HookFilter::default(),
  };
  let of_tools = matches!(hook, ExtensionHook::ToolBefore | ExtensionHook::ToolAfter);
  if of_tools && !filter.urls.is_empty() {
    return Err("filter: it is asked about tools, so it takes `tools` and no `urls`".into());
  }
  if !of_tools && !filter.tools.is_empty() {
    return Err("filter: it is asked about pages, so it takes `urls` and no `tools`".into());
  }
  let run: Function<'js> = required(ctx, given, "run", "a function")?;
  let declaration = HookDeclaration {
    hook,
    filter,
    timeout_ms: optional(ctx, given, "timeoutMs", "a whole number of milliseconds")?,
  };
  let run = SendCallback::save(ctx, run).map_err(|error| thrown(ctx, error))?;
  Ok((declaration, run))
}

fn read_tools<'js>(ctx: &Ctx<'js>, definition: &Object<'js>) -> Read<(Vec<ToolDeclaration>, Vec<Handler>)> {
  let mut tools = Vec::new();
  let mut handlers = Vec::new();
  if let Some(listed) = present(ctx, definition, "tools")? {
    let listed = listed.as_object().ok_or("tools: expected an object of tools by name")?;
    for name in listed.keys::<String>() {
      let name = name.map_err(|error| thrown(ctx, error))?;
      let (tool, handler) = read_tool(ctx, listed, name)?;
      tools.push(tool);
      handlers.push(handler);
    }
  }
  Ok((tools, handlers))
}

fn read_hooks<'js>(ctx: &Ctx<'js>, definition: &Object<'js>) -> Read<(Vec<HookDeclaration>, Vec<SendCallback>)> {
  let mut hooks = Vec::new();
  let mut called = Vec::new();
  if let Some(listed) = present(ctx, definition, "hooks")? {
    let listed = listed.as_object().ok_or("hooks: expected an object of hooks by name")?;
    for name in listed.keys::<String>() {
      let name = name.map_err(|error| thrown(ctx, error))?;
      let (hook, run) = read_hook(ctx, listed, &name).map_err(|message| format!("hooks.{name}: {message}"))?;
      hooks.push(hook);
      called.push(run);
    }
  }
  Ok((hooks, called))
}

fn read_tool<'js>(ctx: &Ctx<'js>, tools: &Object<'js>, name: String) -> Read<(ToolDeclaration, Handler)> {
  let place = format!("tools.{name}");
  let within = |message: String| format!("{place}: {message}");
  if !is_extension_name(&name.replace('_', "-")) {
    return Err(within(
      "a tool's name is lower-case letters, digits, dashes and underscores".into(),
    ));
  }
  let tool: Value<'js> = tools.get(name.as_str()).map_err(|error| within(thrown(ctx, error)))?;
  let tool = tool
    .as_object()
    .ok_or_else(|| within("expected `{ description, run }`".into()))?;
  known(ctx, tool, TOOL_KEYS, &place)?;
  let schema = |key: &str, side: Side| -> Read<Option<Schema<'js>>> {
    let place = format!("{place}.{key}");
    let given = present(ctx, tool, key)?;
    given.map(|given| Schema::read(ctx, &given, &place, side)).transpose()
  };
  let input = schema("input", Side::Input)?;
  let output = schema("output", Side::Output)?;
  let run: Function<'js> = required(ctx, tool, "run", "a function").map_err(within)?;
  let keep = |function: Function<'js>| SendCallback::save(ctx, function).map_err(|error| within(thrown(ctx, error)));
  let validate = input.as_ref().and_then(|schema| schema.validate.clone());
  let handler = Handler {
    run: keep(run)?,
    validate: validate.map(keep).transpose()?,
  };
  let hints = match present(ctx, tool, "hints").map_err(within)? {
    Some(hints) => {
      value::serde_from_js(ctx, hints).map_err(|error| within(format!("hints: {}", thrown(ctx, error))))?
    },
    None => ToolHints::default(),
  };
  let declaration = ToolDeclaration {
    hints,
    title: optional(ctx, tool, "title", "a string").map_err(within)?,
    description: required(ctx, tool, "description", "a string").map_err(within)?,
    input: input.map(|schema| schema.json),
    output: output.map(|schema| schema.json),
    timeout_ms: optional(ctx, tool, "timeoutMs", "a whole number of milliseconds").map_err(within)?,
    name,
  };
  Ok((declaration, handler))
}

#[derive(Clone, Copy)]
enum Side {
  Input,
  Output,
}

/// A schema of the author's choice: plain JSON Schema, or one of a library that
/// follows Standard Schema and says what it is in JSON Schema.
struct Schema<'js> {
  json: Json,
  validate: Option<Function<'js>>,
}

impl<'js> Schema<'js> {
  fn read(ctx: &Ctx<'js>, given: &Value<'js>, place: &str, side: Side) -> Read<Self> {
    let within = |message: String| format!("{place}: {message}");
    let object = given.as_object().ok_or_else(|| within("expected a schema".into()))?;
    let Some(standard) = present(ctx, object, "~standard").map_err(within)? else {
      let json = value::value_to_json(ctx, given.clone()).ok_or_else(|| within("is not JSON Schema".into()))?;
      return Ok(Self { json, validate: None });
    };
    let standard = standard
      .as_object()
      .ok_or_else(|| within("its `~standard` is not an object".into()))?;
    let Some(converters) = present(ctx, standard, "jsonSchema").map_err(within)? else {
      return Err(within(
        "this library does not say what its schemas are in JSON Schema, which agents need. Zod 4.2 and ArkType do; \
         or give JSON Schema"
          .into(),
      ));
    };
    let side = match side {
      Side::Input => "input",
      Side::Output => "output",
    };
    let convert: Function<'js> = converters
      .as_object()
      .and_then(|converters| converters.get(side).ok())
      .ok_or_else(|| within(format!("its `jsonSchema.{side}` is not a function")))?;
    let options = Object::new(ctx.clone())
      .and_then(|options| options.set("target", "draft-2020-12").map(|()| options))
      .map_err(|error| within(thrown(ctx, error)))?;
    let json: Value<'js> = convert.call((options,)).map_err(|error| within(thrown(ctx, error)))?;
    Ok(Self {
      json: value::value_to_json(ctx, json).ok_or_else(|| within("its JSON Schema is not JSON".into()))?,
      validate: Some(required(ctx, standard, "validate", "a function").map_err(within)?),
    })
  }
}

fn thrown(ctx: &Ctx<'_>, error: ferrijs::js::Error) -> String {
  let error: Result<(), _> = Err(error).or_script_error(ctx);
  error.err().map_or_default(|error| error.message)
}

fn known(ctx: &Ctx<'_>, object: &Object<'_>, keys: &[&str], place: &str) -> Read<()> {
  for key in object.keys::<String>() {
    let key = key.map_err(|error| thrown(ctx, error))?;
    if !keys.contains(&key.as_str()) {
      return Err(format!("{place} does not know `{key}`; it takes {}", keys.join(", ")));
    }
  }
  Ok(())
}

fn present<'js>(ctx: &Ctx<'js>, object: &Object<'js>, key: &str) -> Read<Option<Value<'js>>> {
  let value: Value<'js> = object
    .get(key)
    .map_err(|error| format!("{key}: {}", thrown(ctx, error)))?;
  Ok((!value.is_undefined() && !value.is_null()).then_some(value))
}

fn optional<'js, T: ferrijs::js::FromJs<'js>>(
  ctx: &Ctx<'js>,
  object: &Object<'js>,
  key: &str,
  expected: &str,
) -> Read<Option<T>> {
  let Some(value) = present(ctx, object, key)? else {
    return Ok(None);
  };
  value.get().map(Some).map_err(|_| format!("{key}: expected {expected}"))
}

fn required<'js, T: ferrijs::js::FromJs<'js>>(
  ctx: &Ctx<'js>,
  object: &Object<'js>,
  key: &str,
  expected: &str,
) -> Read<T> {
  optional(ctx, object, key, expected)?.ok_or_else(|| format!("{key}: expected {expected}"))
}
