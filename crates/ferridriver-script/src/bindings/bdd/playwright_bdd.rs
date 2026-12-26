//! `playwright-bdd`'s way to declare steps and projects.

use ferrijs::js::{Ctx, Function, Object, Opt, Rest, Value};

use super::registrars::{Bound, StepKind, register_hook_in, register_step_in, text_option};
use crate::bindings::registry::throw_script_error;
use crate::error::ScriptError;

/// Hook registrars exposed on `bindSteps(test)` and `createBdd(test, options?)`,
/// mapping `playwright-bdd` aliases (`BeforeScenario`, `AfterScenario`,
/// `BeforeWorker`, `AfterWorker`) to their canonical Cucumber hook kinds.
const BOUND_HOOK_REGISTRARS: &[(&str, &str)] = &[
  ("Before", "Before"),
  ("After", "After"),
  ("BeforeAll", "BeforeAll"),
  ("AfterAll", "AfterAll"),
  ("BeforeStep", "BeforeStep"),
  ("AfterStep", "AfterStep"),
  ("BeforeScenario", "Before"),
  ("AfterScenario", "After"),
  ("BeforeWorker", "BeforeAll"),
  ("AfterWorker", "AfterAll"),
];

fn build_bound_bdd<'js>(ctx: &Ctx<'js>, options: &Bound) -> ferrijs::js::Result<Object<'js>> {
  let bound = Object::new(ctx.clone())?;
  for (name, kind) in [
    ("Given", StepKind::Given),
    ("When", StepKind::When),
    ("Then", StepKind::Then),
    ("Step", StepKind::Step),
    ("defineStep", StepKind::Step),
    ("And", StepKind::Step),
    ("But", StepKind::Step),
  ] {
    let options = options.clone();
    let f = Function::new(ctx.clone(), move |args: Rest<Value<'_>>| {
      register_step_in(kind, &args.0, &options)
    })?;
    bound.set(name, f)?;
  }
  for (export_name, hook_kind) in BOUND_HOOK_REGISTRARS.iter().copied() {
    let options = options.clone();
    let f = Function::new(ctx.clone(), move |args: Rest<Value<'_>>| {
      register_hook_in(hook_kind, &args.0, &options)
    })?;
    bound.set(export_name, f)?;
  }
  Ok(bound)
}

/// `bindSteps(test)`.
pub(super) fn make_bind_steps_fn<'js>(ctx: &Ctx<'js>) -> ferrijs::js::Result<Function<'js>> {
  Function::new(
    ctx.clone(),
    |ctx: Ctx<'js>, test: Value<'js>| -> ferrijs::js::Result<Object<'js>> {
      let Some(set) = ferrijs_test::test_api::fixture_set_of(&ctx, &test) else {
        return Err(throw_script_error(&ctx, &ScriptError::internal(
          "bindSteps() accepts a \"test\" function as its parameter.\nDid you mean to pass the object `test.extend()`            returned?"
            .to_string(),
        )));
      };
      let bound = Bound {
        fixture_set: Some(set),
        ..Bound::default()
      };
      build_bound_bdd(&ctx, &bound)
    },
  )
}

/// `createBdd(test?, options?)` — drop-in `playwright-bdd` registrar factory.
///
/// Unlike `bindSteps()`, omitting `test` (or passing `undefined`) defaults to
/// the base fixture chain (set 0). `options.worldFixture` makes a
/// fixture the `this` of Cucumber-style steps, and `options.tags` says which
/// scenarios the steps and hooks are for.
pub(super) fn make_create_bdd_fn<'js>(ctx: &Ctx<'js>) -> ferrijs::js::Result<Function<'js>> {
  Function::new(
    ctx.clone(),
    |ctx: Ctx<'js>, test: Opt<Value<'js>>, options: Opt<Value<'js>>| -> ferrijs::js::Result<Object<'js>> {
      let set = match test.0 {
        None => 0,
        Some(v) if v.is_undefined() || v.is_null() => 0,
        Some(v) => {
          let Some(set) = ferrijs_test::test_api::fixture_set_of(&ctx, &v) else {
            return Err(throw_script_error(
              &ctx,
              &ScriptError::internal(
                "createBdd() accepts an optional \"test\" function as its first parameter.\n\
                 Did you mean to pass the object `test.extend()` returned?"
                  .to_string(),
              ),
            ));
          };
          set
        },
      };
      let options = options.0.and_then(|options| options.as_object().cloned());
      let bound = Bound {
        fixture_set: Some(set),
        world_fixture: text_option(options.as_ref(), "worldFixture"),
        tags: text_option(options.as_ref(), "tags"),
      };
      build_bound_bdd(&ctx, &bound)
    },
  )
}

/// Record a `defineBddConfig` / `defineBddProject` call on
/// `ferridriver.bdd.__capturedBddConfigs` so `config_module::evaluate` can
/// translate an untouched `playwright.config.ts` into a ferridriver test config.
fn record_captured_bdd_config<'js>(
  ctx: &Ctx<'js>,
  config: Option<&Object<'js>>,
  output_dir: &str,
  project_name: Option<&str>,
) -> ferrijs::js::Result<()> {
  let g = ctx.globals();
  let Ok(fd) = g.get::<_, Object<'js>>("ferridriver") else {
    return Ok(());
  };
  let Ok(bdd) = fd.get::<_, Object<'js>>("bdd") else {
    return Ok(());
  };
  let list: ferrijs::js::Array<'js> = match bdd.get::<_, Value<'js>>("__capturedBddConfigs") {
    Ok(v) if v.is_array() => v.into_array().ok_or(ferrijs::js::Error::Unknown)?,
    _ => {
      let arr = ferrijs::js::Array::new(ctx.clone())?;
      bdd.set("__capturedBddConfigs", arr.clone())?;
      arr
    },
  };
  let entry = Object::new(ctx.clone())?;
  entry.set("outputDir", output_dir)?;
  if let Some(name) = project_name {
    entry.set("name", name)?;
  }
  if let Some(cfg) = config {
    for key in [
      "features",
      "paths",
      "steps",
      "require",
      "import",
      "featuresRoot",
      "tags",
      "language",
      "examplesTitleFormat",
      "worldParameters",
      "matchKeywords",
      "missingSteps",
      "name",
    ] {
      if let Ok(val) = cfg.get::<_, Value<'js>>(key)
        && !val.is_undefined()
        && !val.is_null()
      {
        entry.set(key, val)?;
      }
    }
  }
  let idx = list.len();
  list.set(idx, entry)?;
  Ok(())
}

/// `defineBddConfig(config)` — returns `config?.outputDir ?? '.features-gen'`
/// for compatibility with `playwright.config.ts`, and records the config so
/// `config_module::evaluate` can wire `features`/`steps` automatically.
pub(super) fn make_define_bdd_config_fn<'js>(ctx: &Ctx<'js>) -> ferrijs::js::Result<Function<'js>> {
  Function::new(
    ctx.clone(),
    |ctx: Ctx<'js>, config: Opt<Value<'js>>| -> ferrijs::js::Result<String> {
      let obj = config.0.and_then(|v| v.as_object().cloned());
      let output_dir = obj
        .as_ref()
        .and_then(|o| o.get::<_, Value<'_>>("outputDir").ok())
        .and_then(|v| v.as_string().and_then(|s| s.to_string().ok()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| ".features-gen".to_string());
      record_captured_bdd_config(&ctx, obj.as_ref(), &output_dir, None)?;
      Ok(output_dir)
    },
  )
}

/// `defineBddProject(config)` — returns `{ name, testDir }` matching
/// `playwright-bdd`'s project helper, and records the project BDD config.
pub(super) fn make_define_bdd_project_fn<'js>(ctx: &Ctx<'js>) -> ferrijs::js::Result<Function<'js>> {
  Function::new(
    ctx.clone(),
    |ctx: Ctx<'js>, config: Opt<Value<'js>>| -> ferrijs::js::Result<Object<'js>> {
      let obj = config.0.and_then(|v| v.as_object().cloned());
      let name = obj
        .as_ref()
        .and_then(|o| o.get::<_, Value<'_>>("name").ok())
        .and_then(|v| v.as_string().and_then(|s| s.to_string().ok()))
        .filter(|s| !s.is_empty());
      let output_dir = obj
        .as_ref()
        .and_then(|o| o.get::<_, Value<'_>>("outputDir").ok())
        .and_then(|v| v.as_string().and_then(|s| s.to_string().ok()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| match &name {
          Some(n) => format!(".features-gen/{n}"),
          None => ".features-gen".to_string(),
        });
      record_captured_bdd_config(&ctx, obj.as_ref(), &output_dir, name.as_deref())?;
      let out = Object::new(ctx.clone())?;
      match name {
        Some(n) => out.set("name", n)?,
        None => out.set("name", Value::new_undefined(ctx))?,
      }
      out.set("testDir", output_dir)?;
      Ok(out)
    },
  )
}

/// `cucumberReporter(type, options?)` — returns `[mappedType, options ?? {}]`.
pub(super) fn make_cucumber_reporter_fn<'js>(ctx: &Ctx<'js>) -> ferrijs::js::Result<Function<'js>> {
  Function::new(
    ctx.clone(),
    |ctx: Ctx<'js>, kind: String, options: Opt<Value<'js>>| -> ferrijs::js::Result<ferrijs::js::Array<'js>> {
      let mapped = match kind.as_str() {
        "json" => "cucumber-json",
        "message" => "messages",
        "html" => "cucumber-html",
        other => other,
      };
      let opts_val = match options.0 {
        Some(v) if !v.is_undefined() && !v.is_null() => v,
        _ => Object::new(ctx.clone())?.into_value(),
      };
      let tuple = ferrijs::js::Array::new(ctx)?;
      tuple.set(0, mapped)?;
      tuple.set(1, opts_val)?;
      Ok(tuple)
    },
  )
}
