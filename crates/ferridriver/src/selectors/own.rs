//! Playwright's `selectors`: the engines a client registered, and the
//! attribute `getByTestId` reads.

use std::borrow::Cow;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use super::{DEFAULT_TEST_ID_ATTRIBUTE, Engine, Selector, SelectorEngineRegistration};
use crate::error::{FerriError, Result};

/// One client's `selectors`. A clone is the same one. A script has its own,
/// over the one of the process, so what a test registers reaches the contexts
/// of its worker and no other's.
#[derive(Debug, Clone, Default)]
pub struct Selectors(Arc<Registered>);

#[derive(Debug, Default)]
struct Registered {
  over: Option<Selectors>,
  engines: RwLock<Vec<SelectorEngineRegistration>>,
  test_id_attribute: RwLock<Option<String>>,
}

/// The `selectors` of a context, which every page of it reads.
pub(crate) type SelectorsSlot = Arc<arc_swap::ArcSwapOption<Selectors>>;

impl Selectors {
  /// The one of the process, which a context has unless it is given another.
  #[must_use]
  pub fn shared() -> &'static Self {
    static SHARED: OnceLock<Selectors> = OnceLock::new();
    SHARED.get_or_init(Self::default)
  }

  /// A new one that has all `self` has, now and later.
  #[must_use]
  pub fn extended(&self) -> Self {
    Self(Arc::new(Registered {
      over: Some(self.clone()),
      ..Registered::default()
    }))
  }

  /// `selectors.register(name, script, options)`, `source` being what
  /// [`super::evaluation_script`] made of the script.
  ///
  /// Playwright refuses any second registration of a name. Here an identical
  /// one is nothing new: a worker keeps its script from one spec file to the
  /// next, and each may register the engines it needs at its top.
  ///
  /// # Errors
  ///
  /// [`FerriError::InvalidArgument`] when the name is registered with a
  /// different script, in Playwright's words.
  pub fn register(&self, name: &str, source: &str, content_script: bool) -> Result<()> {
    let registered = self.engines().into_iter().find(|engine| engine.name == name);
    if let Some(registered) = registered {
      if registered.source == source && registered.content_script == content_script {
        return Ok(());
      }
      return Err(FerriError::InvalidArgument {
        name: "name".to_string(),
        reason: format!("selectors.register: \"{name}\" selector engine has been already registered"),
      });
    }
    let mut engines = self.0.engines.write().unwrap_or_else(PoisonError::into_inner);
    engines.push(SelectorEngineRegistration {
      name: name.to_string(),
      source: source.to_string(),
      content_script,
    });
    Ok(())
  }

  /// Every engine registered so far, in that order.
  #[must_use]
  pub fn engines(&self) -> Vec<SelectorEngineRegistration> {
    let mut engines = self.0.over.as_ref().map_or_default(Self::engines);
    engines.extend_from_slice(&self.0.engines.read().unwrap_or_else(PoisonError::into_inner));
    engines
  }

  /// `selectors.setTestIdAttribute(name)`, for each context that does not say
  /// otherwise itself.
  pub fn set_test_id_attribute(&self, name: &str) {
    *self.0.test_id_attribute.write().unwrap_or_else(PoisonError::into_inner) = Some(name.to_string());
  }

  /// Take [`Self::set_test_id_attribute`] back, as Playwright does before each
  /// test.
  pub fn reset_test_id_attribute(&self) {
    *self.0.test_id_attribute.write().unwrap_or_else(PoisonError::into_inner) = None;
  }

  #[must_use]
  pub fn test_id_attribute(&self) -> Cow<'static, str> {
    let own = self
      .0
      .test_id_attribute
      .read()
      .unwrap_or_else(PoisonError::into_inner)
      .clone();
    match (own, &self.0.over) {
      (Some(own), _) => Cow::Owned(own),
      (None, Some(over)) => over.test_id_attribute(),
      (None, None) => Cow::Borrowed(DEFAULT_TEST_ID_ATTRIBUTE),
    }
  }

  /// The parts of `selector` as the page takes them. They bring the engines
  /// registered here along, which a page that has not seen them yet adds.
  ///
  /// # Errors
  ///
  /// When `selector` does not parse, or names an engine nobody registered.
  pub fn parts_json(&self, selector: &str) -> Result<String> {
    self.parts_of(&super::parse(selector)?, selector)
  }

  pub(crate) fn parts_of(&self, parsed: &Selector, selector: &str) -> Result<String> {
    let engines = self.engines();
    for part in &parsed.parts {
      let Engine::Own(name) = &part.engine else { continue };
      let bare = name.strip_suffix(":light").unwrap_or(name);
      if !engines.iter().any(|engine| engine.name == bare) {
        return Err(FerriError::invalid_selector(
          selector,
          format!("Unknown engine \"{name}\" while parsing selector {selector}"),
        ));
      }
    }
    let parts = super::build_parts_json(parsed);
    let test_id = self.test_id_attribute();
    if engines.is_empty() && test_id == DEFAULT_TEST_ID_ATTRIBUTE {
      return Ok(parts);
    }
    let engines: Vec<_> = engines
      .iter()
      .map(|engine| serde_json::json!({ "name": engine.name, "source": engine.source }))
      .collect();
    let own = serde_json::json!({ "engines": engines, "testId": test_id });
    Ok(match parts.strip_prefix("[{") {
      Some(rest) => format!("[{{\"own\":{own},{rest}"),
      None => parts,
    })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn an_engine_is_of_who_registered_it() {
    let process = Selectors::default();
    let (one, other) = (process.extended(), process.extended());
    process.register("everywhere", "({})", false).unwrap();
    one.register("mine", "({ query: 1 })", false).unwrap();
    other.register("mine", "({ query: 2 })", false).unwrap();

    let parts = one.parts_json("mine=p >> everywhere=b").unwrap();
    assert!(parts.contains("query: 1") && !parts.contains("query: 2"), "{parts}");
    assert!(one.parts_json("mine:light=p").is_ok());
    let unknown = process.parts_json("mine=p").unwrap_err().to_string();
    assert!(
      unknown.contains("Unknown engine \"mine\" while parsing selector mine=p"),
      "{unknown}"
    );

    one.register("mine", "({ query: 1 })", false).expect("the same again");
    let taken = one.register("mine", "({ query: 3 })", false).unwrap_err().to_string();
    assert!(
      taken.contains("\"mine\" selector engine has been already registered"),
      "{taken}"
    );
    assert!(one.register("everywhere", "({ query: 3 })", false).is_err());
  }

  #[test]
  fn a_selector_is_sent_bare_where_nothing_was_registered() {
    let selectors = Selectors::default();
    assert_eq!(selectors.parts_json("p").unwrap(), r#"[{"engine":"css","body":"p"}]"#);
    selectors.set_test_id_attribute("data-pw");
    let extended = selectors.extended();
    assert_eq!(extended.test_id_attribute(), "data-pw");
    extended.set_test_id_attribute("data-qa");
    assert_eq!(
      (selectors.test_id_attribute(), extended.test_id_attribute()),
      ("data-pw".into(), "data-qa".into())
    );
    let parts: serde_json::Value = serde_json::from_str(&extended.parts_json("p").unwrap()).unwrap();
    assert_eq!(parts[0]["own"]["testId"], "data-qa");
    assert_eq!(parts[0]["engine"], "css");
  }
}
