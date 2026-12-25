//! `Given`, `When`, `Then` and the hooks: what a call to one of them registers.

use ferrijs::host::Saved as Persistent;
use ferrijs::js::{Ctx, Function, Object, Value};

use crate::bindings::registry::{
  HookReg, PageUse, StepReg, as_function, function_source, parse_destructured_keys, throw_script_error, with_registry,
};
use crate::error::ScriptError;

/// Cucumber step keyword. `Step` is keyword-agnostic (`defineStep`,
/// `And`, `But`); matching in the core is keyword-agnostic anyway.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
  Given,
  When,
  Then,
  Step,
}

/// The step registrars installed as GLOBALS, and the kind each records.
///
/// A const rather than an inline array because `CONTRIBUTION_POINTS`
/// has to name every one of them and a test checks that it does — an
/// entry added here that nobody documented is caught rather than
/// shipped.
pub(crate) const STEP_REGISTRARS: &[(&str, StepKind)] = &[
  ("Given", StepKind::Given),
  ("When", StepKind::When),
  ("Then", StepKind::Then),
  ("defineStep", StepKind::Step),
  ("And", StepKind::Step),
  ("But", StepKind::Step),
];

/// The cucumber hooks installed as globals, in registration order.
pub(crate) const CUCUMBER_HOOKS: &[&str] = &["Before", "After", "BeforeAll", "AfterAll", "BeforeStep", "AfterStep"];

impl StepKind {
  #[must_use]
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Given => "Given",
      Self::When => "When",
      Self::Then => "Then",
      Self::Step => "Step",
    }
  }
}

/// Read an optional `{ timeout }` (milliseconds) off an options object
/// arg, mirroring cucumber-js `Given(pat, { timeout }, fn)` /
/// `Before({ timeout }, fn)`.
fn timeout_from_opts(args: &[Value<'_>]) -> Option<u64> {
  args.iter().find_map(|v| {
    let o = v.as_object()?;
    if v.as_function().is_some() {
      return None;
    }
    o.get::<_, f64>("timeout")
      .ok()
      .map(crate::bindings::convert::f64_to_u64)
  })
}

/// Extract a JS `RegExp`'s `source`, preserving any Rust-regex-supported
/// inline flags (`i`, `m`, `s`) by wrapping as `(?flags:source)`.
pub(super) fn extract_regexp_pattern(obj: &Object<'_>) -> Option<String> {
  let src = obj.get::<_, String>("source").ok()?;
  let flags = obj.get::<_, String>("flags").ok().unwrap_or_default();
  let mut inline = String::new();
  for ch in flags.chars() {
    if matches!(ch, 'i' | 'm' | 's') && !inline.contains(ch) {
      inline.push(ch);
    }
  }
  if inline.is_empty() {
    Some(src)
  } else {
    Some(format!("(?{inline}:{src})"))
  }
}

fn pattern_of(a: &Value<'_>) -> Result<(String, bool), ScriptError> {
  if let Some(s) = a.as_string() {
    return Ok((s.to_string().map_err(|e| ScriptError::internal(e.to_string()))?, false));
  }
  if let Some(o) = a.as_object()
    && let Some(src) = extract_regexp_pattern(o)
  {
    return Ok((src, true));
  }
  Err(ScriptError::internal(
    "step pattern must be a string or RegExp".to_string(),
  ))
}

pub(super) fn ctx_of<'js>(args: &[Value<'js>]) -> Result<Ctx<'js>, ferrijs::js::Error> {
  args
    .first()
    .map(|v| v.ctx().clone())
    .ok_or(ferrijs::js::Error::MissingArgs { expected: 1, given: 0 })
}

pub(super) fn register_step(kind: StepKind, args: &[Value<'_>]) -> ferrijs::js::Result<()> {
  register_step_in(kind, args, &Bound::default())
}

/// What `createBdd(test, options)` has decided for the steps and hooks that
/// are registered with what it returned.
#[derive(Debug, Clone, Default)]
pub(super) struct Bound {
  pub fixture_set: Option<usize>,
  pub world_fixture: Option<String>,
  /// The scenarios they are there for.
  pub tags: Option<String>,
}

impl Bound {
  /// The scenarios that these and `own` are for.
  fn tags_with(&self, own: Option<String>) -> Option<String> {
    match (&self.tags, own) {
      (Some(bound), Some(own)) => Some(format!("( {bound} ) and ( {own} )")),
      (bound, own) => own.or_else(|| bound.clone()),
    }
  }
}

/// The options object of `args`, if it has one.
fn options_of<'js>(args: &[Value<'js>]) -> Option<Object<'js>> {
  let options = args.iter().find(|arg| arg.is_object() && !arg.is_function());
  options.and_then(|options| options.as_object().cloned())
}

pub(super) fn text_option(options: Option<&Object<'_>>, name: &str) -> Option<String> {
  let value = options?.get::<_, Value<'_>>(name).ok()?;
  let text = value.as_string()?.to_string().ok()?;
  Some(text).filter(|text| !text.trim().is_empty())
}

/// `{ lock: 'users' }` or `{ lock: ['users', 'orders'] }`.
fn locks_option(options: Option<&Object<'_>>) -> Vec<String> {
  let several = options.and_then(|options| options.get::<_, Vec<String>>("lock").ok());
  several.unwrap_or_else(|| text_option(options, "lock").into_iter().collect())
}

fn capture_call_site(ctx: &Ctx<'_>) -> (Option<String>, u32) {
  match crate::bindings::call_site::capture_frame(ctx) {
    Some((file, line, _col)) if !file.is_empty() => (Some(file), line),
    _ => (None, 0),
  }
}

fn with_world_fixture_requested(requested: Option<Vec<String>>, world_fixture: Option<&str>) -> Option<Vec<String>> {
  let Some(wf) = world_fixture else {
    return requested;
  };
  let mut list = requested.unwrap_or_default();
  if !list.iter().any(|n| n == wf) {
    list.push(wf.to_string());
  }
  Some(list)
}

pub(super) fn register_step_in(kind: StepKind, args: &[Value<'_>], bound: &Bound) -> ferrijs::js::Result<()> {
  let Bound {
    fixture_set,
    world_fixture,
    ..
  } = bound.clone();
  let ctx = ctx_of(args)?;
  let pattern = args
    .first()
    .ok_or_else(|| throw_script_error(&ctx, &ScriptError::internal("step pattern missing".to_string())))?;
  let (pat, is_regex) = pattern_of(pattern).map_err(|e| throw_script_error(&ctx, &e))?;
  // `Given(pattern, fn)` or `Given(pattern, options, fn)`: the body is
  // the last function argument.
  let func = args.iter().skip(1).rev().find_map(as_function).ok_or_else(|| {
    throw_script_error(
      &ctx,
      &ScriptError::internal(format!("step `{pat}` has no function body")),
    )
  })?;
  let timeout_ms = timeout_from_opts(&args[1..]);
  let options = options_of(&args[1..]);
  let options = options.as_ref();
  let tags = bound.tags_with(text_option(options, "tags"));
  let locks = locks_option(options);
  let any_arity = options.is_some_and(|options| options.get::<_, bool>("arityCheck").is_ok_and(|check| !check));
  let requested = with_world_fixture_requested(requested_fixtures(&func), world_fixture.as_deref());
  if world_fixture.is_none() {
    note_unnamed_fixtures(fixture_set, requested.as_ref(), "step", &pat);
  }
  let arity = declared_arity(&func);
  let page_use = function_source(&func).map_or(PageUse::Passed, |source| PageUse::of(&source));
  let (file, line) = capture_call_site(&ctx);
  let saved = Persistent::save(&ctx, func);
  with_registry(&ctx, |reg| {
    reg.steps.push(StepReg {
      page_use,
      any_arity,
      tags,
      locks,
      kind,
      pattern: pat,
      is_regex,
      func: saved,
      timeout_ms,
      fixture_set,
      world_fixture,
      requested,
      arity,
      file,
      line,
    });
  })
  .map_err(|e| throw_script_error(&ctx, &e))
}

/// A body bound to a fixture chain takes its fixtures from the object
/// pattern of its first parameter. A plain identifier there — the
/// classic cucumber `function (world)` style — names nothing, so the
/// chain's fixtures are not set up for it; it still receives the same
/// object, with the scenario's browser bindings, the World surface and
/// every `auto` fixture on it.
///
/// That is supported, not a mistake, so it is a named diagnostic rather
/// than a warning: `RUST_LOG=ferridriver::script=debug` (or `--verbose`)
/// answers "why is my fixture undefined in this step" in one line.
fn note_unnamed_fixtures(fixture_set: Option<usize>, requested: Option<&Vec<String>>, kind: &str, what: &str) {
  if fixture_set.is_none() || requested.is_some() {
    return;
  }
  tracing::debug!(
    target: "ferridriver::script",
    %kind,
    definition = %what,
    "bdd.fixtures.not_destructured: `{what}` takes a plain identifier as its first parameter, so no fixture of \
     the chain it was bound to is set up for it. Write ({{ myFixture }}, …) to name what it needs — page, \
     context, request, browser and the World surface are on that same object either way"
  );
}

fn declared_arity(func: &Function<'_>) -> usize {
  func.get::<_, usize>("length").unwrap_or(0)
}

/// The fixtures a step or hook body names. A parameterless ARROW names
/// none and cannot reach the World. A parameterless classic `function`
/// can, through `this` (`function () { this.page.goto(...) }`, the shape
/// every cucumber-js suite is written in), so what it uses is unknowable
/// rather than nothing.
///
/// Calls `Function.prototype.toString()` ONCE per registration.
fn requested_fixtures(func: &Function<'_>) -> Option<Vec<String>> {
  let src = function_source(func)?;
  let requested = parse_destructured_keys(&src)?;
  if requested.is_empty() && is_classic_function_source(&src) {
    return None;
  }
  Some(requested)
}

fn is_classic_function_source(src: &str) -> bool {
  let src = src.trim_start();
  let src = src.strip_prefix("async").map_or(src, str::trim_start);
  src.starts_with("function")
}

pub(super) fn register_hook(kind: &str, args: &[Value<'_>]) -> ferrijs::js::Result<()> {
  register_hook_in(kind, args, &Bound::default())
}

pub(super) fn register_hook_in(kind: &str, args: &[Value<'_>], bound: &Bound) -> ferrijs::js::Result<()> {
  let Bound {
    fixture_set,
    world_fixture,
    ..
  } = bound.clone();
  let ctx = ctx_of(args)?;
  let first = args
    .first()
    .ok_or_else(|| throw_script_error(&ctx, &ScriptError::internal(format!("{kind} hook missing"))))?;
  let (tags, name, order, func) = if let Some(f) = as_function(first) {
    (None, None, None, f)
  } else {
    let (tags, name, order) = if let Some(s) = first.as_string() {
      let tag_str = s
        .to_string()
        .map_err(|e| throw_script_error(&ctx, &ScriptError::internal(e.to_string())))?;
      (Some(tag_str), None, None)
    } else if let Some(o) = first.as_object() {
      let tags = o
        .get::<_, Value<'_>>("tags")
        .ok()
        .and_then(|v| v.as_string().and_then(|s| s.to_string().ok()));
      let name = o
        .get::<_, Value<'_>>("name")
        .ok()
        .and_then(|v| v.as_string().and_then(|s| s.to_string().ok()));
      let order = o.get::<_, i32>("order").ok();
      (tags, name, order)
    } else {
      (None, None, None)
    };
    let f = args.iter().skip(1).find_map(as_function).ok_or_else(|| {
      throw_script_error(
        &ctx,
        &ScriptError::internal(format!("{kind} hook has no function body")),
      )
    })?;
    (tags, name, order, f)
  };
  let tags = bound.tags_with(tags);
  let timeout_ms = timeout_from_opts(args);
  let is_worker_hook = matches!(kind, "BeforeAll" | "AfterAll");
  // `BeforeAll` / `AfterAll` run without a scenario, so they get the
  // worker hook world (`browser`, `$workerInfo`) rather than a scenario bag.
  let requested = if is_worker_hook {
    requested_fixtures(&func)
  } else {
    with_world_fixture_requested(requested_fixtures(&func), world_fixture.as_deref())
  };
  if !is_worker_hook && world_fixture.is_none() {
    note_unnamed_fixtures(fixture_set, requested.as_ref(), "hook", kind);
  }
  let arity = declared_arity(&func);
  let page_use = match function_source(&func).map_or(PageUse::Passed, |source| PageUse::of(&source)) {
    PageUse::Named => PageUse::Named,
    // What it takes may be the World.
    _ if arity > 0 => PageUse::Passed,
    other => other,
  };
  let (file, line) = capture_call_site(&ctx);
  let saved = Persistent::save(&ctx, func);
  with_registry(&ctx, |reg| {
    reg.hooks.push(HookReg {
      page_use,
      kind: kind.to_string(),
      name,
      order,
      tags,
      func: saved,
      timeout_ms,
      fixture_set,
      world_fixture,
      requested,
      arity,
      file,
      line,
    });
  })
  .map_err(|e| throw_script_error(&ctx, &e))
}
