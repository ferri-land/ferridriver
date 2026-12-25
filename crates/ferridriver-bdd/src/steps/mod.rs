//! The steps every suite has.
//!
//! They are about what a person does and sees: things are named as they are on
//! the page (see [`crate::element`]), not by selector. What is particular to
//! one site belongs in steps of its own.

pub mod api;
pub mod assertion;
pub mod browser;
pub mod capture;
pub mod clock;
pub mod form;
pub mod interaction;
mod json;
pub mod navigation;
pub mod network;
pub mod state;
pub mod variable;
pub mod wait;

use crate::step::{DataTable, StepError};

/// `url` on the server of the run, if it names none itself.
pub(crate) fn resolve_url(url: &str) -> String {
  let absolute = url.contains("://") || url.starts_with("data:") || url.starts_with("about:");
  match ferridriver_test::config::run_base_url() {
    Some(base) if !absolute => format!(
      "{}/{}",
      base.trim_end_matches('/'),
      url.strip_prefix('/').unwrap_or(url)
    ),
    _ => url.to_string(),
  }
}

/// The names and values of a table with two columns.
pub(crate) fn pairs(table: Option<&DataTable>) -> Result<Vec<(String, String)>, StepError> {
  let table = table.ok_or_else(|| StepError::from("a table of names and values has to follow the step"))?;
  let pair = |row: &Vec<String>| match row.as_slice() {
    [name, value] => Ok((name.clone(), value.clone())),
    _ => Err(StepError::from("each row is a name and a value")),
  };
  table.raw().iter().map(pair).collect()
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;
  use std::sync::atomic::{AtomicUsize, Ordering};

  use crate::registry::StepRegistry;
  use crate::step::{DataTable, StepKind, StepLocation, StepRegistration};
  use crate::world::BrowserWorld;

  /// Steps a built-in expression matches, with each optional part and without.
  fn synthesize_samples(expr: &str) -> Vec<String> {
    let base = expr
      .replace("{string}", "\"sample\"")
      .replace("{element}", "the \"Sample\" button")
      .replace("{elements}", "\"Sample\" buttons")
      .replace("{state}", "enabled")
      .replace("{duration}", "2 minutes")
      .replace("{int}", "2")
      .replace("{float}", "1.5")
      .replace("{word}", "sample");
    for optional in ["(s)", "(es)"] {
      if base.contains(optional) {
        let plural = optional.trim_matches(['(', ')']);
        return vec![base.replace(optional, plural), base.replace(optional, "")];
      }
    }
    vec![base]
  }

  fn is_builtin_step_file(file: &str) -> bool {
    file.contains("steps/") || file.contains("steps\\")
  }

  #[test]
  fn builtin_steps_compile_without_errors() {
    let total_inventory = inventory::iter::<StepRegistration>.into_iter().count();
    let builtin_inventory = inventory::iter::<StepRegistration>
      .into_iter()
      .filter(|r| is_builtin_step_file(r.file))
      .count();

    let registry = StepRegistry::build();
    assert_eq!(
      registry.steps().len(),
      total_inventory,
      "one or more registered steps failed to compile into StepRegistry"
    );
    assert!(
      builtin_inventory >= 80,
      "expected at least 80 built-in steps, found {builtin_inventory}"
    );
  }

  #[test]
  fn builtin_steps_have_zero_internal_ambiguity() {
    let registry = StepRegistry::build();

    let mut checked = 0_usize;
    for def in registry.steps() {
      if !is_builtin_step_file(&def.location.file) {
        continue;
      }
      // The `within N seconds, <inner step>` wrapper is a raw regex tested separately.
      if def.expression.starts_with("^within ") {
        continue;
      }

      for sample in synthesize_samples(&def.expression) {
        match registry.find_match(&sample) {
          Ok(matched) => {
            assert_eq!(
              matched.def.expression, def.expression,
              "sample {sample:?} synthesized from {:?} unexpectedly matched {:?}",
              def.expression, matched.def.expression
            );
          },
          Err(err) => {
            panic!(
              "built-in step {:?} ({}) failed single-match check with sample {sample:?}: {err}",
              def.expression, def.location
            );
          },
        }
        checked += 1;
      }
    }

    assert!(checked >= 80, "expected >= 80 synthesized samples, checked {checked}");

    // Test the `within` wrapper separately with real inner steps (singular and plural).
    for sample in [
      r#"within 1 second, I should see "Tea""#,
      r#"within 50 seconds, the "Total" row should contain "12""#,
    ] {
      let matched = registry.find_match(sample).unwrap_or_else(|e| panic!("{sample}: {e}"));
      assert!(
        matched.def.expression.starts_with("^within "),
        "expected within wrapper for {sample:?}, got {:?}",
        matched.def.expression
      );
    }

    let samples = [
      r#"I should see "Welcome back""#,
      r#"I should see the "Welcome" heading"#,
      r#"I should see "Tea" in the "Cart" section"#,
      r#"I should see 3 "Delete" buttons in the first table"#,
      r#"I click the 2nd "Delete" button in the "Ada" row"#,
      r#"I fill the "Email" field with "ada@example.com""#,
      r#"the "Pay" button should be disabled"#,
      r#"the "Terms" checkbox should not be checked"#,
      r#"a POST request to "/api/orders" should have been sent"#,
      r#"no DELETE request to "/api/orders" should have been sent"#,
      "30 minutes pass",
      "I am at 52.37, 4.89",
    ];
    for sample in samples {
      assert!(
        registry.find_match(sample).is_ok(),
        "not matched by one step alone: {sample:?} -> {:?}",
        registry.find_match(sample).err()
      );
    }
  }

  #[test]
  fn the_documentation_has_every_step() {
    let docs = include_str!("../../../../site/docs/bdd/steps.md");
    let steps = StepRegistry::build();
    let steps = steps.steps().iter().filter(|step| step.builtin && !step.is_regex);
    let missing: Vec<&str> = steps
      .map(|step| step.expression.as_str())
      .filter(|step| !docs.contains(&format!("| `{step}` |")))
      .collect();
    assert_eq!(missing, Vec::<&str>::new());
  }

  #[tokio::test]
  async fn within_seconds_preserves_world_vars_state_table_and_docstring() {
    #[derive(Clone)]
    struct CounterState(Arc<AtomicUsize>);

    let mut registry = StepRegistry::build();
    registry
      .register(
        StepKind::Then,
        "__test_within_stateful_check",
        Arc::new(|world, _params, table, docstring| {
          Box::pin(async move {
            let counter = world
              .get_state::<CounterState>()
              .ok_or_else(|| crate::step::StepError::from("typed state was wiped"))?
              .0
              .fetch_add(1, Ordering::SeqCst)
              + 1;
            if world.var("token") != Some("secret") {
              return Err(crate::step::StepError::from("world var was wiped"));
            }
            if table.map(DataTable::len) != Some(2) {
              return Err(crate::step::StepError::from("data table was lost"));
            }
            if docstring != Some("payload") {
              return Err(crate::step::StepError::from("docstring was lost"));
            }
            if counter < 2 {
              return Err(crate::step::StepError::from("not ready yet"));
            }
            world.set_var("done", "yes");
            Ok(())
          })
        }),
        StepLocation::new("steps/mod.rs", 1),
      )
      .unwrap();

    let registry = Arc::new(registry);
    let test_info = Arc::new(ferridriver_test::model::TestInfo::new_anonymous());
    let request = Arc::new(ferridriver::http_client::HttpClient::new(
      ferridriver::http_client::HttpClientOptions::default(),
    ));
    let mut world =
      BrowserWorld::without_browser(test_info, request, ferridriver_test::config::BrowserConfig::default());
    world.set_registry(Arc::clone(&registry));
    world.set_var("token", "secret");
    world.set_state(CounterState(Arc::new(AtomicUsize::new(0))));

    let matched = registry
      .find_match("within 2 seconds, __test_within_stateful_check")
      .unwrap();
    let table = DataTable::new(vec![vec!["a".into()], vec!["b".into()]]);
    (matched.def.handler)(&mut world, matched.params, Some(&table), Some("payload"))
      .await
      .unwrap();

    assert_eq!(world.var("done"), Some("yes"));
    assert_eq!(world.get_state::<CounterState>().unwrap().0.load(Ordering::SeqCst), 2);
  }

  #[tokio::test]
  async fn what_a_step_remembers_stands_in_later_ones() {
    let registry = Arc::new(StepRegistry::build());
    let test_info = Arc::new(ferridriver_test::model::TestInfo::new_anonymous());
    let request = Arc::new(ferridriver::http_client::HttpClient::new(
      ferridriver::http_client::HttpClientOptions::default(),
    ));
    let mut world =
      BrowserWorld::without_browser(test_info, request, ferridriver_test::config::BrowserConfig::default());
    world.set_registry(Arc::clone(&registry));
    world
      .run_step(r#"I remember "Say \"hi\"" as "greeting""#)
      .await
      .unwrap();
    world.run_step(r#"I remember "3" as "count""#).await.unwrap();

    let params = |text: &str| world.find_step(&registry, text, None).unwrap().params;
    let element = params(r#"I click the "$greeting" button"#).remove(0).as_string();
    assert_eq!(element, r#"the "Say \"hi\"" button"#, "a quote in it ends no name");
    assert_eq!(
      params(r#"I should see "$$5 for $count""#).remove(0).as_string(),
      "$5 for 3"
    );
    assert_eq!(
      params(r#"I should see $count "Delete" buttons"#).remove(0).as_int(),
      Some(3)
    );
  }
}
