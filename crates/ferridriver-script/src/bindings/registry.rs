//! What Gherkin steps, hooks and parameter types a realm has registered. The
//! functions that register them are in [`super::bdd`].

use ferrijs::host::Saved as Persistent;
use ferrijs::js::{Constructor, Ctx, Function, Object, Value};

use crate::error::ScriptError;

use super::bdd::StepKind;

/// One Cucumber attachment produced by `this.attach(...)` /
/// `this.log(...)` during a scenario. Drained by the BDD layer into the
/// test result so the messages / HTML / Allure reporters surface it
/// (screenshot- and text-on-failure).
#[derive(Debug, Clone)]
pub struct ScriptAttachment {
  pub media_type: String,
  pub bytes: Vec<u8>,
  pub file_name: Option<String>,
}

/// What steps and hooks attached and nobody has taken yet. The host shares it
/// with the VM, so that it can take what a step attached without asking.
#[derive(Debug, Clone, Default)]
pub struct AttachmentQueue(std::sync::Arc<std::sync::Mutex<Vec<ScriptAttachment>>>);

impl AttachmentQueue {
  pub(crate) fn push(&self, attachment: ScriptAttachment) {
    let mut queue = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    queue.push(attachment);
  }

  #[must_use]
  pub fn take(&self) -> Vec<ScriptAttachment> {
    let mut queue = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    std::mem::take(&mut *queue)
  }
}

/// Every step, hook and parameter type that a realm registered, which hosts read
/// back and call by position.
#[derive(Default)]
pub(crate) struct BddRegistry {
  pub(crate) steps: Vec<StepReg>,
  pub(crate) hooks: Vec<HookReg>,
  pub(crate) param_types: Vec<ParamTypeReg>,
  /// Attachments queued by the running scenario's `this.attach`/`log`/`link`.
  /// Drained per scenario by the BDD layer; cleared by `begin_scenario`.
  pub(crate) attachments: AttachmentQueue,
  /// What `setParallelCanAssign` was given by `atMostOnePicklePerTag`.
  pub(crate) exclusive_tags: Vec<String>,
  pub(crate) default_timeout_ms: u64,
  /// Set when the suite explicitly called `setDefaultTimeout(...)`, so
  /// seeding from `stepTimeout` of the config will not overwrite it.
  pub(crate) default_timeout_explicit: bool,
  /// `setDefinitionFunctionWrapper(fn)` — wraps every step and hook body
  /// (cross-cut: retry/trace/log). Applied in [`invoke_step`] and [`invoke_hook`].
  pub(crate) def_fn_wrapper: Option<Persistent<Function<'static>>>,
  pub(crate) world_ctor: Option<Persistent<Constructor<'static>>>,
  pub(crate) current_world: Option<Persistent<Object<'static>>>,
  /// Per-VM cached `attach`, `log`, `link`, `skip` functions installed on
  /// every scenario's World object (built once per VM rather than per scenario).
  pub(crate) cached_attach: Option<Persistent<Function<'static>>>,
  pub(crate) cached_log: Option<Persistent<Function<'static>>>,
  pub(crate) cached_link: Option<Persistent<Function<'static>>>,
  pub(crate) cached_skip: Option<Persistent<Function<'static>>>,
}

/// How the body of a step or hook may come by the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageUse {
  /// It has no way to.
  None,
  /// Through something of the World, should that use the page.
  World,
  /// Through what it hands the World to or calls on it.
  Passed,
  /// It says so.
  Named,
}

impl PageUse {
  /// What the source of a function tells.
  pub(crate) fn of(source: &str) -> Self {
    let word = |text: &str, at: usize, len: usize| {
      let part = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
      let before = text.get(..at).and_then(|text| text.chars().next_back());
      let after = text.get(at + len..).and_then(|text| text.chars().next());
      !before.is_some_and(part) && !after.is_some_and(part)
    };
    let names = |name: &str| {
      source
        .match_indices(name)
        .any(|(at, name)| word(source, at, name.len()))
    };
    if PAGE_WORDS.iter().any(|name| names(name)) {
      return Self::Named;
    }
    let mut found = Self::None;
    for (at, this) in source.match_indices("this") {
      if !word(source, at, this.len()) {
        continue;
      }
      found = Self::World;
      let rest = source.get(at + this.len()..).unwrap_or_default().trim_start();
      let property = rest.strip_prefix("?.").or_else(|| rest.strip_prefix('.'));
      let own = property.is_some_and(|property| {
        let after = property
          .trim_start()
          .trim_start_matches(|c: char| c.is_alphanumeric() || c == '_' || c == '$');
        !after.trim_start().starts_with('(')
      });
      if !own {
        return Self::Passed;
      }
    }
    found
  }
}

/// What the page, and all that leads to one, is called on a World.
pub const PAGE_WORDS: [&str; 3] = ["page", "context", "browser"];

pub(crate) struct StepReg {
  pub(crate) kind: StepKind,
  pub(crate) pattern: String,
  pub(crate) is_regex: bool,
  pub(crate) func: Persistent<Function<'static>>,
  /// Per-step `{ timeout }` (ms) from `Given(pat, { timeout }, fn)`.
  /// `None` ⇒ the registry default. Enforced in [`invoke_step`].
  pub(crate) timeout_ms: Option<u64>,
  /// The fixture set this step resolves its first parameter from, when
  /// it was registered through `bindSteps(test)` / `createBdd(test)`.
  /// `None` ⇒ the ambient `Given`/`When`/`Then`, which resolve from the base chain.
  pub(crate) fixture_set: Option<usize>,
  /// Optional `playwright-bdd` `createBdd(test, { worldFixture })` fixture name.
  /// When set, `this` is bound to `world[worldFixture]` and cucumber positional
  /// arguments are passed without a leading fixtures object.
  pub(crate) world_fixture: Option<String>,
  /// How it may come by the page, for one that names no fixtures.
  pub(crate) page_use: PageUse,
  /// Fixture names destructured from the body's first parameter.
  /// `None` when that parameter is a plain identifier (the cucumber
  /// World style) or a rest pattern, which names nothing resolvable.
  pub(crate) requested: Option<Vec<String>>,
  /// The body's declared parameter count (`fn.length`), which decides
  /// whether it takes the World first or cucumber-js's bare arguments.
  pub(crate) arity: usize,
  /// `{ arityCheck: false }`: it may take more than a step has to give.
  pub(crate) any_arity: bool,
  /// A tag expression: the scenarios it is there for.
  pub(crate) tags: Option<String>,
  /// What a scenario with this step has to itself while it runs.
  pub(crate) locks: Vec<String>,
  /// Bundled JS call-site file captured at registration time.
  pub(crate) file: Option<String>,
  /// Bundled JS call-site 1-based line captured at registration time.
  pub(crate) line: u32,
}

pub(crate) struct HookReg {
  pub(crate) kind: String,
  pub(crate) name: Option<String>,
  pub(crate) order: Option<i32>,
  pub(crate) tags: Option<String>,
  pub(crate) func: Persistent<Function<'static>>,
  /// Per-hook `{ timeout }` (ms). `None` ⇒ registry default.
  pub(crate) timeout_ms: Option<u64>,
  /// The fixture set a `bindSteps(test)` / `createBdd(test)` hook resolves from.
  pub(crate) fixture_set: Option<usize>,
  /// Optional `playwright-bdd` `createBdd(test, { worldFixture })` fixture name.
  pub(crate) world_fixture: Option<String>,
  /// How it may come by the page, for one that names no fixtures.
  pub(crate) page_use: PageUse,
  /// Fixture names destructured from the body's first parameter (see
  /// [`StepReg::requested`]).
  pub(crate) requested: Option<Vec<String>>,
  /// See [`StepReg::arity`].
  pub(crate) arity: usize,
  /// Bundled JS call-site file captured at registration time.
  pub(crate) file: Option<String>,
  /// Bundled JS call-site 1-based line captured at registration time.
  pub(crate) line: u32,
}

pub(crate) struct ParamTypeReg {
  pub(crate) name: String,
  pub(crate) regexps: Vec<String>,
  pub(crate) use_for_snippets: bool,
  pub(crate) prefer_for_regexp_match: bool,
  /// Optional `transformer` fn from `defineParameterType`. Applied to
  /// the matched text in [`invoke_step`] so the step receives a typed
  /// value (cucumber-js parity).
  pub(crate) transformer: Option<Persistent<Function<'static>>>,
}

pub(crate) fn with_registry<R>(ctx: &Ctx<'_>, f: impl FnOnce(&mut BddRegistry) -> R) -> Result<R, ScriptError> {
  ferrijs::host::with(ctx, f).ok_or_else(|| ScriptError::internal("bdd registry not installed".to_string()))
}

/// Give the realm an empty registry. `false` when it has one.
pub(crate) fn install(ctx: &Ctx<'_>, default_timeout_ms: u64) -> bool {
  if ferrijs::host::with(ctx, |_: &mut BddRegistry| ()).is_some() {
    return false;
  }
  ferrijs::host::set(
    ctx,
    BddRegistry {
      default_timeout_ms,
      ..BddRegistry::default()
    },
  );
  true
}

/// Throw `e` as a real JS `Error` carrying its own `name` and whole message.
pub(crate) fn throw_script_error(ctx: &Ctx<'_>, e: &ScriptError) -> ferrijs::js::Error {
  crate::bindings::convert::throw_named(ctx, e.name.as_deref().unwrap_or("Error"), e.message.clone())
}

pub(crate) fn as_function<'js>(v: &Value<'js>) -> Option<Function<'js>> {
  v.as_function().cloned()
}

/// Source text of a JS function (`Function.prototype.toString`).
pub(crate) fn function_source(func: &Function<'_>) -> Option<String> {
  let to_string: Function<'_> = func.as_object()?.get("toString").ok()?;
  to_string.call::<_, String>((ferrijs::js::This(func.clone()),)).ok()
}

/// Balanced-brace, string- and comment-aware parser for the destructured keys
/// of a JS function's first parameter.
///
/// Returns:
/// - `Some(vec![])` when the function is provably parameterless (`() => {}`,
///   `function () {}`).
/// - `Some(keys)` when the first parameter is an object destructuring pattern
///   with statically known property names (even with nested destructuring,
///   object/array/string default values, or inline comments).
/// - `None` when the first parameter is not an object pattern, contains a rest
///   element (`...rest`) or computed key (`[k]`), or the source is malformed.
#[must_use]
pub(crate) fn parse_destructured_keys(src: &str) -> Option<Vec<String>> {
  let bytes = src.as_bytes();
  let mut i = skip_ws_and_comments(bytes, 0);

  // Optional `async` prefix.
  if let Some(next) = match_keyword(bytes, i, b"async") {
    i = skip_ws_and_comments(bytes, next);
  }

  // Optional `function [*] [name]` header, or concise method `name(...)`.
  if let Some(next) = match_keyword(bytes, i, b"function") {
    i = skip_ws_and_comments(bytes, next);
    if bytes.get(i) == Some(&b'*') {
      i = skip_ws_and_comments(bytes, i + 1);
    }
    if bytes.get(i).is_some_and(|&b| is_ident_start(b)) {
      i = skip_ident(bytes, i);
      i = skip_ws_and_comments(bytes, i);
    }
  } else if bytes.get(i).is_some_and(|&b| is_ident_start(b)) {
    // Either a single-arg arrow (`world => ...`, which must return `None`) or
    // a concise method shorthand (`method({ page }) {}`, which has `(` next).
    let after_ident = skip_ws_and_comments(bytes, skip_ident(bytes, i));
    if bytes.get(after_ident) == Some(&b'(') {
      i = after_ident;
    } else {
      return None;
    }
  }

  // Expect `(` starting the parameter list.
  if bytes.get(i) != Some(&b'(') {
    return None;
  }
  i = skip_ws_and_comments(bytes, i + 1);

  // `()` — provably parameterless.
  if bytes.get(i) == Some(&b')') {
    return Some(Vec::new());
  }

  // First parameter must start with `{`.
  if bytes.get(i) != Some(&b'{') {
    return None;
  }
  i += 1;

  let mut keys = Vec::new();
  loop {
    i = skip_ws_and_comments(bytes, i);
    match bytes.get(i).copied() {
      None => return None,
      Some(b'}') => return Some(keys),
      Some(b',') => {
        // Empty element / trailing comma.
        i += 1;
        continue;
      },
      Some(b'.') if bytes.get(i..i + 3) == Some(b"...") => {
        // Rest element makes the destructured key set unknowable.
        return None;
      },
      Some(b'[') => {
        // Computed property name `[expr]: target` is dynamic/unknowable.
        return None;
      },
      Some(_) => {},
    }

    // Parse property key (string literal or identifier).
    let (key, next_i) = parse_property_key(src, bytes, i)?;
    i = skip_ws_and_comments(bytes, next_i);

    // After the key we expect one of `,`, `}`, `:`, or `=`.
    match bytes.get(i).copied() {
      Some(b',') => {
        keys.push(key);
        i += 1;
      },
      Some(b'}') => {
        keys.push(key);
        return Some(keys);
      },
      Some(b':' | b'=') => {
        keys.push(key);
        i = skip_entry_tail(bytes, i + 1)?;
        if bytes.get(i) == Some(&b',') {
          i += 1;
        }
      },
      _ => return None,
    }
  }
}

fn is_ident_start(b: u8) -> bool {
  b.is_ascii_alphabetic() || b == b'_' || b == b'$' || b >= 0x80
}

fn is_ident_continue(b: u8) -> bool {
  is_ident_start(b) || b.is_ascii_digit()
}

fn skip_ident(bytes: &[u8], mut i: usize) -> usize {
  while bytes.get(i).is_some_and(|&b| is_ident_continue(b)) {
    i += 1;
  }
  i
}

fn match_keyword(bytes: &[u8], i: usize, kw: &[u8]) -> Option<usize> {
  let end = i + kw.len();
  if bytes.get(i..end) != Some(kw) {
    return None;
  }
  if bytes.get(end).is_some_and(|&b| is_ident_continue(b)) {
    return None;
  }
  Some(end)
}

fn skip_ws_and_comments(bytes: &[u8], mut i: usize) -> usize {
  loop {
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
      i += 1;
    }
    if bytes.get(i..i + 2) == Some(b"//") {
      i += 2;
      while let Some(&b) = bytes.get(i) {
        i += 1;
        if b == b'\n' {
          break;
        }
      }
      continue;
    }
    if bytes.get(i..i + 2) == Some(b"/*") {
      i += 2;
      let mut closed = false;
      while i + 1 < bytes.len() {
        if bytes.get(i..i + 2) == Some(b"*/") {
          i += 2;
          closed = true;
          break;
        }
        i += 1;
      }
      if !closed {
        return bytes.len();
      }
      continue;
    }
    return i;
  }
}

fn skip_quoted(bytes: &[u8], quote: u8, mut i: usize) -> Option<usize> {
  // `i` points right after the opening quote.
  while let Some(&b) = bytes.get(i) {
    if b == b'\\' {
      i += 2;
      continue;
    }
    if b == quote {
      return Some(i + 1);
    }
    i += 1;
  }
  None
}

fn skip_template(bytes: &[u8], mut i: usize) -> Option<usize> {
  // `i` points right after the opening backtick.
  while let Some(&b) = bytes.get(i) {
    if b == b'\\' {
      i += 2;
      continue;
    }
    if b == b'`' {
      return Some(i + 1);
    }
    if b == b'$' && bytes.get(i + 1) == Some(&b'{') {
      i = skip_balanced_braces(bytes, i + 2)?;
      continue;
    }
    i += 1;
  }
  None
}

fn skip_balanced_braces(bytes: &[u8], mut i: usize) -> Option<usize> {
  let mut depth: usize = 1;
  while i < bytes.len() {
    i = skip_ws_and_comments(bytes, i);
    let b = *bytes.get(i)?;
    match b {
      b'\'' | b'"' => i = skip_quoted(bytes, b, i + 1)?,
      b'`' => i = skip_template(bytes, i + 1)?,
      b'{' => {
        depth += 1;
        i += 1;
      },
      b'}' => {
        depth -= 1;
        i += 1;
        if depth == 0 {
          return Some(i);
        }
      },
      _ => i += 1,
    }
  }
  None
}

fn parse_property_key(src: &str, bytes: &[u8], i: usize) -> Option<(String, usize)> {
  match bytes.get(i).copied()? {
    q @ (b'\'' | b'"') => {
      let end = skip_quoted(bytes, q, i + 1)?;
      let raw = src.get(i + 1..end - 1)?;
      // Unescape basic backslash escapes inside quoted property names.
      let mut unescaped = String::with_capacity(raw.len());
      let mut chars = raw.chars();
      while let Some(c) = chars.next() {
        if c == '\\' {
          if let Some(next) = chars.next() {
            unescaped.push(next);
          }
        } else {
          unescaped.push(c);
        }
      }
      (!unescaped.is_empty()).then_some((unescaped, end))
    },
    b if is_ident_start(b) => {
      let end = skip_ident(bytes, i);
      let key = src.get(i..end)?;
      (!key.is_empty()).then_some((key.to_string(), end))
    },
    _ => None,
  }
}

/// Skip the value / renamed target / default expression of a top-level
/// destructuring entry until the matching top-level `,` or closing `}`.
fn skip_entry_tail(bytes: &[u8], mut i: usize) -> Option<usize> {
  let mut brace_depth: usize = 0;
  let mut bracket_depth: usize = 0;
  let mut paren_depth: usize = 0;
  while i < bytes.len() {
    i = skip_ws_and_comments(bytes, i);
    let b = *bytes.get(i)?;
    match b {
      b'\'' | b'"' => i = skip_quoted(bytes, b, i + 1)?,
      b'`' => i = skip_template(bytes, i + 1)?,
      b'{' => {
        brace_depth += 1;
        i += 1;
      },
      b'}' => {
        if brace_depth == 0 && bracket_depth == 0 && paren_depth == 0 {
          return Some(i);
        }
        brace_depth = brace_depth.saturating_sub(1);
        i += 1;
      },
      b'[' => {
        bracket_depth += 1;
        i += 1;
      },
      b']' => {
        bracket_depth = bracket_depth.saturating_sub(1);
        i += 1;
      },
      b'(' => {
        paren_depth += 1;
        i += 1;
      },
      b')' => {
        paren_depth = paren_depth.saturating_sub(1);
        i += 1;
      },
      b',' if brace_depth == 0 && bracket_depth == 0 && paren_depth == 0 => {
        return Some(i);
      },
      _ => i += 1,
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use super::parse_destructured_keys;

  fn v(items: &[&str]) -> Vec<String> {
    items.iter().map(ToString::to_string).collect()
  }

  #[test]
  fn the_source_of_a_step_tells_whether_it_can_reach_the_page() {
    use super::PageUse;
    let of = PageUse::of;
    assert_eq!(of("(n, item) => { cart[item] = n; }"), PageUse::None);
    assert_eq!(of("function (n) { this.cart = {}; this.cart.add(n) }"), PageUse::World);
    assert_eq!(of("function () { return this.login() }"), PageUse::Passed);
    assert_eq!(of("function () { const world = this; }"), PageUse::Passed);
    assert_eq!(of("function () { return helper(this) }"), PageUse::Passed);
    assert_eq!(of("function () { return this.page.goto('/') }"), PageUse::Named);
    assert_eq!(of("function () { const { browser } = this }"), PageUse::Named);
    assert_eq!(of("function () { this.pages = 3; thisIsNot(1) }"), PageUse::World);
  }

  #[test]
  fn parse_destructured_keys_handles_nested_defaults_strings_and_comments() {
    assert_eq!(parse_destructured_keys("() => {}"), Some(Vec::new()));
    assert_eq!(parse_destructured_keys("async () => {}"), Some(Vec::new()));
    assert_eq!(parse_destructured_keys("function () {}"), Some(Vec::new()));
    assert_eq!(parse_destructured_keys("async function named() {}"), Some(Vec::new()));
    assert_eq!(parse_destructured_keys("world => world.page"), None);
    assert_eq!(parse_destructured_keys("async world => world.page"), None);
    assert_eq!(parse_destructured_keys("(world, n) => {}"), None);
    assert_eq!(parse_destructured_keys("({ page, ...rest }) => {}"), None);
    assert_eq!(parse_destructured_keys("({ [dynamicKey]: v }) => {}"), None);

    assert_eq!(
      parse_destructured_keys("async ({ page, ctx: { user, role = 'a,b' } }) => {}"),
      Some(v(&["page", "ctx"]))
    );
    assert_eq!(
      parse_destructured_keys("({ opts = { a: 1, b: { c: 2 } }, sep = ',', page }) => {}"),
      Some(v(&["opts", "sep", "page"]))
    );
    assert_eq!(
      parse_destructured_keys("({ tpl = `a,${foo(1, 2)},b`, arr = [1, 2], request }) => {}"),
      Some(v(&["tpl", "arr", "request"]))
    );
    assert_eq!(
      parse_destructured_keys("({ /* leading, comma */ page, // line comment\n $tags, $testInfo, $step }) => {}"),
      Some(v(&["page", "$tags", "$testInfo", "$step"]))
    );
    assert_eq!(
      parse_destructured_keys("async function named({ request, testInfo: info } = {}) {}"),
      Some(v(&["request", "testInfo"]))
    );
    assert_eq!(
      parse_destructured_keys("({ 'kebab-key': val, \"quoted\": q, }) => {}"),
      Some(v(&["kebab-key", "quoted"]))
    );
    assert_eq!(
      parse_destructured_keys("method({ page, api }) {}"),
      Some(v(&["page", "api"]))
    );
  }
}
