//! Step registry: collects step definitions from inventory + runtime registration.

use std::fmt::Write as _;
use std::sync::OnceLock;

use rustc_hash::FxHashMap;

use crate::expression;
use crate::hook::{Hook, HookRegistration, HookRegistry};
use crate::param_type::{CustomParamType, ParameterTypeRegistration, ParameterTypeRegistry};
use crate::step::{
  MatchError, StepDef, StepHandler, StepLocation, StepMatch, StepOptions, StepParam, StepRegistration, StepScope,
};
use ferridriver_test::tags::TagExpression;

/// Two-tier acceleration structure for fast step matching:
/// - Tier 1: O(1) exact-literal lookup for parameterless fixed-text expressions.
/// - Tier 2: Single-pass DFA `RegexSet` over all remaining regex/parameterized steps.
struct StepIndex {
  exact: FxHashMap<String, Vec<usize>>,
  regex_set: regex::RegexSet,
  regex_step_indices: Vec<usize>,
  /// The steps no set can hold.
  backtracking: Vec<usize>,
}

impl StepIndex {
  fn build(steps: &[StepDef]) -> Self {
    let mut exact: FxHashMap<String, Vec<usize>> = FxHashMap::default();
    let mut regex_patterns: Vec<&str> = Vec::new();
    let mut regex_step_indices: Vec<usize> = Vec::new();
    let mut backtracking: Vec<usize> = Vec::new();

    for (idx, def) in steps.iter().enumerate() {
      if is_exact_literal_step(def) {
        exact.entry(def.expression.clone()).or_default().push(idx);
      } else if matches!(def.regex, expression::Pattern::Backtracking(_)) {
        backtracking.push(idx);
      } else {
        regex_patterns.push(def.regex.as_str());
        regex_step_indices.push(idx);
      }
    }

    // All patterns are already valid compiled `Regex`es; if `RegexSet::new` ever
    // hits the compiled DFA size limit, fall back to a larger size limit before
    // degrading gracefully to an empty set (checked below).
    let regex_set = regex::RegexSet::new(&regex_patterns).unwrap_or_else(|_| {
      regex::RegexSetBuilder::new(&regex_patterns)
        .size_limit(64 * 1024 * 1024)
        .build()
        .unwrap_or_else(|_| regex::RegexSet::empty())
    });

    Self {
      exact,
      regex_set,
      regex_step_indices,
      backtracking,
    }
  }
}

impl StepIndex {
  /// The steps whose regex may match `text`: all of them where the set was
  /// too large to build.
  fn candidates(&self, text: &str) -> Vec<usize> {
    if self.regex_set.is_empty() {
      return self
        .regex_step_indices
        .iter()
        .chain(&self.backtracking)
        .copied()
        .collect();
    }
    let matches = self.regex_set.matches(text).into_iter();
    matches
      .filter_map(|at| self.regex_step_indices.get(at).copied())
      .chain(self.backtracking.iter().copied())
      .collect()
  }
}

/// Whether `def` matches exclusively the exact string `def.expression` with zero captures.
fn is_exact_literal_step(def: &StepDef) -> bool {
  if !def.param_infos.is_empty() {
    return false;
  }
  let escaped = regex::escape(&def.expression);
  let pattern = def.regex.as_str();
  pattern.len() == escaped.len() + 2
    && pattern.starts_with('^')
    && pattern.ends_with('$')
    && pattern.get(1..pattern.len() - 1) == Some(escaped.as_str())
}

/// The parameter types of this crate's library.
fn library_types() -> ParameterTypeRegistry {
  let mut types = ParameterTypeRegistry::new();
  let registered = inventory::iter::<ParameterTypeRegistration>.into_iter();
  for reg in registered.filter(|reg| is_builtin(reg.file)) {
    let param_type = CustomParamType {
      builtin: true,
      use_for_snippets: false,
      ..CustomParamType::from(reg)
    };
    if let Err(e) = types.register(param_type) {
      tracing::error!("failed to register parameter type \"{}\": {}", reg.name, e);
    }
  }
  types
}

impl From<&ParameterTypeRegistration> for CustomParamType {
  fn from(reg: &ParameterTypeRegistration) -> Self {
    Self {
      transformer: reg.transformer_factory.map(|factory| factory()),
      ..Self::new(reg.name, (reg.regex)())
    }
  }
}

fn registration_options(reg: &StepRegistration) -> ferridriver::error::Result<StepOptions> {
  Ok(StepOptions {
    fixtures: None,
    tags: reg.tags.map(TagExpression::parse).transpose()?,
    locks: reg.locks.iter().map(ToString::to_string).collect(),
    without_browser: reg.without_browser,
  })
}

/// Whether `file` is of this crate's library.
fn is_builtin(file: &str) -> bool {
  let source = file!().strip_suffix("registry.rs");
  source
    .and_then(|source| file.strip_prefix(source))
    .is_some_and(|file| file.starts_with("steps") || file == "element.rs")
}

/// Central registry of step definitions and hooks.
pub struct StepRegistry {
  steps: Vec<StepDef>,
  hooks: HookRegistry,
  param_types: ParameterTypeRegistry,
  /// Those of this crate's own steps, whatever the suite calls its types.
  library_types: ParameterTypeRegistry,
  /// A definition is for steps of its own kind of keyword only.
  match_keywords: bool,
  /// Of the scenarios with one of these tags, one runs at a time.
  exclusive_tags: Vec<String>,
  index: OnceLock<StepIndex>,
}

impl StepRegistry {
  /// A registry without steps or hooks, for a suite that brings them all.
  /// `{element}` and the other parameter types of the library are there to be
  /// used.
  #[must_use]
  pub fn empty() -> Self {
    let library = library_types();
    Self {
      steps: Vec::new(),
      hooks: HookRegistry::new(),
      param_types: library.clone(),
      library_types: library,
      match_keywords: false,
      exclusive_tags: Vec::new(),
      index: OnceLock::new(),
    }
  }

  /// Every step, hook and parameter type registered in Rust.
  #[must_use]
  pub fn build() -> Self {
    Self::with_builtin_steps(true)
  }

  /// [`Self::build`], with this crate's own steps only when `builtin`.
  #[must_use]
  pub fn with_builtin_steps(builtin: bool) -> Self {
    let mut registry = Self::empty();

    // Its own first, so that its steps are of its own parameter types and a
    // suite can go on to give these names to others.
    if builtin {
      registry.push_registered(true);
    }
    registry.push_registered(false);

    // Collect hook registrations from #[before], #[after] macros.
    for reg in inventory::iter::<HookRegistration> {
      let tag_filter = match reg.tag_filter {
        None => None,
        Some(raw) => match TagExpression::parse(raw) {
          Ok(expr) => Some(expr),
          Err(e) => {
            tracing::error!(
              "skipping hook at {}:{} with invalid tag filter \"{}\": {}",
              reg.file,
              reg.line,
              raw,
              e
            );
            continue;
          },
        },
      };

      registry.hooks.register(Hook {
        point: reg.point,
        tag_filter,
        order: reg.order,
        handler: (reg.handler_factory)(),
        location: StepLocation::new(reg.file, reg.line),
      });
    }

    registry
  }

  /// Push the parameter types and steps the macros registered, those of this
  /// crate's library or the others.
  fn push_registered(&mut self, builtin: bool) {
    let types = inventory::iter::<ParameterTypeRegistration>.into_iter();
    for reg in types.filter(|reg| !builtin && !is_builtin(reg.file)) {
      if let Err(e) = self.param_types.register(CustomParamType::from(reg)) {
        tracing::error!("failed to register parameter type \"{}\": {}", reg.name, e);
      }
    }
    let steps = inventory::iter::<StepRegistration>.into_iter();
    for reg in steps.filter(|reg| is_builtin(reg.file) == builtin) {
      let location = StepLocation::new(reg.file, reg.line);
      let handler = (reg.handler_factory)();
      let registered = registration_options(reg)
        .and_then(|options| self.push_step(reg.kind, reg.expression, reg.is_regex, handler, location, options));
      if let Err(e) = registered {
        tracing::error!(
          "failed to compile step \"{}\" at {}:{}: {}",
          reg.expression,
          reg.file,
          reg.line,
          e
        );
      }
    }
  }

  fn get_or_build_index(&self) -> &StepIndex {
    self.index.get_or_init(|| StepIndex::build(&self.steps))
  }

  /// Register a step definition at runtime (for NAPI/TS step registration).
  pub fn register_step(&mut self, def: StepDef) {
    self.steps.push(def);
    let _ = self.index.take();
  }

  /// Register a step from an expression string and handler.
  ///
  /// # Errors
  ///
  /// When `expr` is not a valid Cucumber expression.
  pub fn register(
    &mut self,
    kind: crate::step::StepKind,
    expr: &str,
    handler: StepHandler,
    location: StepLocation,
  ) -> ferridriver::error::Result<()> {
    self.push_step(kind, expr, false, handler, location, StepOptions::default())
  }

  /// Register a step from a raw regex pattern (not a Cucumber expression).
  /// All capture groups are extracted as string params.
  ///
  /// # Errors
  ///
  /// When `pattern` is not a valid regex.
  pub fn register_regex(
    &mut self,
    kind: crate::step::StepKind,
    pattern: &str,
    handler: StepHandler,
    location: StepLocation,
  ) -> ferridriver::error::Result<()> {
    self.push_step(kind, pattern, true, handler, location, StepOptions::default())
  }

  /// Register a step with `options`, such as the fixture chain of a JS step,
  /// so a scenario using it sets up exactly the fixtures its steps name.
  ///
  /// # Errors
  ///
  /// When `pattern` is not a valid regex or Cucumber expression.
  pub fn register_with(
    &mut self,
    kind: crate::step::StepKind,
    pattern: &str,
    is_regex: bool,
    handler: StepHandler,
    location: StepLocation,
    options: StepOptions,
  ) -> ferridriver::error::Result<()> {
    self.push_step(kind, pattern, is_regex, handler, location, options)
  }

  /// Whether a definition is for steps of its own kind of keyword only, as
  /// `matchKeywords` of `playwright-bdd` has it.
  pub fn set_match_keywords(&mut self, on: bool) {
    self.match_keywords = on;
  }

  /// The step registered last does nothing with a page.
  pub(crate) fn last_without_browser(&mut self) {
    if let Some(step) = self.steps.last_mut() {
      step.options.without_browser = true;
    }
  }

  /// Of the scenarios with one of `tags`, one runs at a time.
  pub fn set_exclusive_tags(&mut self, tags: Vec<String>) {
    self.exclusive_tags = tags;
  }

  #[must_use]
  pub fn exclusive_tags(&self) -> &[String] {
    &self.exclusive_tags
  }

  fn push_step(
    &mut self,
    kind: crate::step::StepKind,
    pattern: &str,
    is_regex: bool,
    handler: StepHandler,
    location: StepLocation,
    options: StepOptions,
  ) -> ferridriver::error::Result<()> {
    let expression::CompiledExpression {
      regex,
      param_types,
      param_infos,
    } = match (is_regex, &options.fixtures) {
      (false, _) => expression::compile_with_custom(pattern, &self.param_types)?,
      (true, Some(_)) => expression::compile_typed_regex(pattern, &self.param_types)?,
      // A Rust step says itself what it takes a group as.
      (true, None) => expression::compile_regex(pattern)?,
    };
    self.steps.push(StepDef {
      builtin: options.fixtures.is_none() && is_builtin(&location.file),
      kind,
      expression: pattern.to_string(),
      is_regex,
      regex,
      param_types,
      param_infos,
      handler,
      location,
      options,
    });
    let _ = self.index.take();
    Ok(())
  }

  /// Register a custom parameter type for Cucumber expressions.
  ///
  /// # Errors
  ///
  /// As [`ParameterTypeRegistry::register`](crate::param_type::ParameterTypeRegistry::register).
  pub fn register_param_type(&mut self, param_type: CustomParamType) -> ferridriver::error::Result<()> {
    self.param_types.register(param_type)
  }

  /// Access the hook registry.
  #[must_use]
  pub fn hooks(&self) -> &HookRegistry {
    &self.hooks
  }

  /// Mutable access to the hook registry.
  pub fn hooks_mut(&mut self) -> &mut HookRegistry {
    &mut self.hooks
  }

  /// Find the matching step definition for a given step text.
  ///
  /// Matching is keyword-agnostic per the Cucumber specification:
  /// a Given step definition can match a When step line and vice versa.
  ///
  /// A step of the suite goes before one of this crate's library.
  ///
  /// Uses a two-tier index: O(1) exact-literal lookup for fixed-text steps
  /// and a single-pass DFA `RegexSet` for parameterized/regex steps, running
  /// capture extraction only on matched candidates.
  ///
  /// # Errors
  ///
  /// - [`MatchError::Undefined`] when no definition matches.
  /// - [`MatchError::Ambiguous`] when more than one definition matches.
  /// - [`MatchError::ParamParse`] when a definition matched syntactically but
  ///   parameter conversion failed (e.g., integer overflow).
  pub fn find_match(&self, text: &str) -> Result<StepMatch<'_>, MatchError> {
    self.find_in(text, StepScope::default())
  }

  /// [`Self::find_match`] for a step where it stands in a feature.
  ///
  /// # Errors
  ///
  /// As [`Self::find_match`].
  pub fn find_in(&self, text: &str, scope: StepScope<'_>) -> Result<StepMatch<'_>, MatchError> {
    let index = self.get_or_build_index();

    let mut matched: Vec<(usize, &StepDef, Vec<StepParam>)> = Vec::new();
    let mut parse_error: Option<(String, String)> = None;

    // Tier 1: O(1) exact-literal lookup.
    if let Some(exact_indices) = index.exact.get(text) {
      for &step_idx in exact_indices {
        if let Some(def) = self.steps.get(step_idx).filter(|def| self.applies(def, scope)) {
          matched.push((step_idx, def, Vec::new()));
        }
      }
    }

    // Tier 2: Single-pass DFA RegexSet lookup.
    let regex_candidates = index.candidates(text);

    for step_idx in regex_candidates {
      let Some(def) = self.steps.get(step_idx).filter(|def| self.applies(def, scope)) else {
        continue;
      };
      let Some(captures) = def.regex.captures(text) else {
        continue;
      };
      match expression::extract_params_with_custom(
        &captures,
        &def.param_types,
        &def.param_infos,
        Some(if def.builtin {
          &self.library_types
        } else {
          &self.param_types
        }),
      ) {
        Ok(params) => matched.push((step_idx, def, params)),
        Err(err) => {
          if parse_error.is_none() {
            parse_error = Some((def.expression.clone(), err.to_string()));
          }
        },
      }
    }

    if matched.iter().any(|(_, def, _)| !def.builtin) {
      matched.retain(|(_, def, _)| !def.builtin);
    }

    match matched.len() {
      0 => {
        if let Some((expression, message)) = parse_error {
          tracing::debug!(
            target: "ferridriver::bdd::step",
            text,
            expression,
            message,
            "step parameter parse error"
          );
          Err(MatchError::ParamParse {
            step_text: text.to_string(),
            expression,
            message,
          })
        } else {
          tracing::debug!(target: "ferridriver::bdd::step", text, "step UNDEFINED — no match");
          Err(MatchError::Undefined {
            text: text.to_string(),
            suggestions: self.suggest(text),
          })
        }
      },
      1 => {
        let Some((_, def, params)) = matched.into_iter().next() else {
          return Err(MatchError::Undefined {
            text: text.to_string(),
            suggestions: self.suggest(text),
          });
        };
        tracing::debug!(target: "ferridriver::bdd::step", text, expression = def.expression, "step matched");
        Ok(StepMatch { def, params })
      },
      _ => {
        matched.sort_by_key(|(idx, _, _)| *idx);
        tracing::warn!(target: "ferridriver::bdd::step", text, count = matched.len(), "step AMBIGUOUS");
        Err(MatchError::Ambiguous {
          text: text.to_string(),
          matches: matched.iter().map(|(_, def, _)| def.location.clone()).collect(),
          expressions: matched.iter().map(|(_, def, _)| def.expression.clone()).collect(),
        })
      },
    }
  }

  /// Whether `def` is there for a step in `scope`.
  fn applies(&self, def: &StepDef, scope: StepScope<'_>) -> bool {
    use crate::step::StepKind;
    let of_kind = def.builtin
      || !self.match_keywords
      || def.kind == StepKind::Step
      || scope.kind.is_none_or(|kind| kind == def.kind);
    let tagged = match (&def.options.tags, scope.tags) {
      (Some(expression), Some(tags)) => expression.matches(tags),
      _ => true,
    };
    of_kind && tagged
  }

  /// Every definition `text` matches in `scope`, in the order they were
  /// registered.
  #[must_use]
  pub fn definitions_of(&self, text: &str, scope: StepScope<'_>) -> Vec<&StepDef> {
    let index = self.get_or_build_index();
    let mut found = index.candidates(text);
    found.retain(|at| self.steps[*at].regex.is_match(text));
    found.extend(index.exact.get(text).into_iter().flatten());
    found.retain(|at| self.applies(&self.steps[*at], scope));
    if found.iter().any(|at| !self.steps[*at].builtin) {
      found.retain(|at| !self.steps[*at].builtin);
    }
    found.sort_unstable();
    found.iter().map(|at| &self.steps[*at]).collect()
  }

  #[must_use]
  pub fn param_types(&self) -> &ParameterTypeRegistry {
    &self.param_types
  }

  /// List all registered step definitions.
  #[must_use]
  pub fn steps(&self) -> &[StepDef] {
    &self.steps
  }

  /// Generate suggestions for an undefined step (simple substring matching).
  fn suggest(&self, text: &str) -> Vec<String> {
    let text_lower = text.to_lowercase();
    let words: Vec<&str> = text_lower.split_whitespace().collect();

    let mut scored: Vec<(usize, &str)> = self
      .steps
      .iter()
      .map(|def| {
        let expr_lower = def.expression.to_lowercase();
        let score = words.iter().filter(|w| expr_lower.contains(**w)).count();
        (score, def.expression.as_str())
      })
      .filter(|(score, _)| *score > 0)
      .collect();

    scored.sort_by_key(|&(score, _)| std::cmp::Reverse(score));
    scored.truncate(5);
    scored.into_iter().map(|(_, expr)| expr.to_string()).collect()
  }

  /// All step definitions as Markdown, by the file they are in.
  #[must_use]
  pub fn reference(&self) -> String {
    let mut files: Vec<&str> = Vec::new();
    for step in &self.steps {
      if !files.contains(&&*step.location.file) {
        files.push(&step.location.file);
      }
    }
    files.sort_unstable();
    let mut output = String::from("# Steps\n");
    for file in files {
      let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
      let name = name.split('.').next().unwrap_or(name);
      let _ = write!(output, "\n## {name}\n\n");
      for step in self.steps.iter().filter(|step| step.location.file == file) {
        let keyword = match step.kind {
          crate::step::StepKind::Step => "*".to_string(),
          kind => kind.to_string(),
        };
        let _ = writeln!(output, "- `{keyword} {}`", step.expression);
      }
    }
    output
  }
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;

  use super::*;
  use crate::step::StepKind;

  fn noop_handler() -> StepHandler {
    Arc::new(|_, _, _, _| Box::pin(async { Ok(()) }))
  }

  #[test]
  fn a_step_of_the_suite_goes_before_one_of_the_library() {
    let mut reg = StepRegistry::build();
    let click = r#"I click the "Pay" button"#;
    assert!(reg.find_match(click).unwrap().def.builtin);
    let own = |line| StepLocation::new("steps/pay.ts", line);
    reg
      .register(StepKind::When, "I click the {string} button", noop_handler(), own(1))
      .unwrap();
    assert_eq!(reg.find_match(click).unwrap().def.location.file, "steps/pay.ts");
    assert_eq!(reg.definitions_of(click, StepScope::default()).len(), 1);
    reg
      .register(StepKind::When, "I click the {string} button", noop_handler(), own(2))
      .unwrap();
    assert!(matches!(reg.find_match(click), Err(MatchError::Ambiguous { .. })));
  }

  #[test]
  fn a_definition_may_be_for_some_scenarios_and_keywords_only() {
    let mut reg = StepRegistry::empty();
    for (kind, tag, line) in [(StepKind::Given, "@game", 1), (StepKind::When, "@video", 2)] {
      let options = StepOptions {
        tags: Some(TagExpression::parse(tag).unwrap()),
        ..StepOptions::default()
      };
      let at = StepLocation::new("play.ts", line);
      reg
        .register_with(kind, "I play", false, noop_handler(), at, options)
        .unwrap();
    }
    let tags = |tag: &str| [tag.to_string()];
    let line = |reg: &StepRegistry, tag: &str, kind| {
      let scope = StepScope {
        kind: Some(kind),
        tags: Some(&tags(tag)),
      };
      reg.find_in("I play", scope).ok().map(|found| found.def.location.line)
    };
    assert_eq!(line(&reg, "@game", StepKind::When), Some(1));
    assert_eq!(line(&reg, "@video", StepKind::When), Some(2));
    assert_eq!(line(&reg, "@other", StepKind::When), None);
    reg.set_match_keywords(true);
    assert_eq!(line(&reg, "@game", StepKind::When), None);
    assert_eq!(line(&reg, "@game", StepKind::Given), Some(1));
  }

  #[test]
  fn a_suite_may_call_its_own_type_an_element() {
    let mut reg = StepRegistry::build();
    reg
      .register_param_type(CustomParamType::new("element", "water|fire"))
      .unwrap();
    reg
      .register(
        StepKind::Given,
        "I bend {element}",
        noop_handler(),
        StepLocation::new("bend.ts", 1),
      )
      .unwrap();
    assert_eq!(reg.find_match("I bend fire").unwrap().params[0].as_string(), "fire");
    let click = reg.find_match("I click the button").unwrap();
    assert!(matches!(click.params[0], StepParam::Element(_)));
  }

  #[test]
  fn two_tier_index_matches_exact_and_parameterized_steps() {
    let mut reg = StepRegistry::empty();
    reg
      .register(
        StepKind::Given,
        "the user is logged in",
        noop_handler(),
        StepLocation::new("a.rs", 1),
      )
      .unwrap();
    reg
      .register(
        StepKind::When,
        "I add {int} item(s) to cart",
        noop_handler(),
        StepLocation::new("a.rs", 2),
      )
      .unwrap();
    reg
      .register_regex(
        StepKind::Then,
        r"^status code is (\d+)$",
        noop_handler(),
        StepLocation::new("a.rs", 3),
      )
      .unwrap();

    // Verify tier placement.
    let index = reg.get_or_build_index();
    assert!(index.exact.contains_key("the user is logged in"));
    assert_eq!(index.regex_step_indices.len(), 2);

    let m1 = reg.find_match("the user is logged in").unwrap();
    assert_eq!(m1.def.expression, "the user is logged in");
    assert_eq!(m1.params, [] as [StepParam; 0]);

    let m2 = reg.find_match("I add 5 items to cart").unwrap();
    assert_eq!(m2.params, vec![StepParam::Int(5)]);

    let m3 = reg.find_match("status code is 200").unwrap();
    assert_eq!(m3.params, vec![StepParam::Word("200".into())]);
  }

  #[test]
  fn index_invalidates_when_new_steps_are_registered() {
    let mut reg = StepRegistry::empty();
    reg
      .register(
        StepKind::Given,
        "step one",
        noop_handler(),
        StepLocation::new("a.rs", 1),
      )
      .unwrap();
    assert!(reg.find_match("step one").is_ok());
    assert!(matches!(reg.find_match("step two"), Err(MatchError::Undefined { .. })));

    reg
      .register(
        StepKind::Given,
        "step two",
        noop_handler(),
        StepLocation::new("a.rs", 2),
      )
      .unwrap();
    assert!(reg.find_match("step two").is_ok());
  }

  #[test]
  fn detects_ambiguity_across_exact_and_regex_tiers() {
    let mut reg = StepRegistry::empty();
    reg
      .register(
        StepKind::Given,
        "I click submit",
        noop_handler(),
        StepLocation::new("a.rs", 1),
      )
      .unwrap();
    reg
      .register(
        StepKind::When,
        "I click {word}",
        noop_handler(),
        StepLocation::new("a.rs", 2),
      )
      .unwrap();

    let err = reg.find_match("I click submit").err().expect("must be ambiguous");
    match err {
      MatchError::Ambiguous { expressions, .. } => {
        assert_eq!(expressions, vec!["I click submit", "I click {word}"]);
      },
      other => panic!("expected Ambiguous, got {other:?}"),
    }
  }

  #[test]
  fn propagates_param_parse_error_instead_of_undefined() {
    let mut reg = StepRegistry::empty();
    reg
      .register(
        StepKind::Given,
        "I have {int} items",
        noop_handler(),
        StepLocation::new("a.rs", 1),
      )
      .unwrap();

    // Overflows i64::MAX — matches `{int}` regex `-?\d+` but fails `i64::parse`.
    let err = reg
      .find_match("I have 9999999999999999999999999999 items")
      .err()
      .expect("must fail with ParamParse");
    assert!(
      matches!(err, MatchError::ParamParse { ref expression, .. } if expression == "I have {int} items"),
      "expected ParamParse, got {err:?}"
    );
  }
}
