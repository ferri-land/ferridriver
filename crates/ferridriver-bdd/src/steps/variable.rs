//! Values a scenario remembers. `$name` in a later step is what `name` is.

use ferridriver_bdd_macros::{step, when};

use crate::element::Element;
use crate::step::StepError;

#[step("I remember {string} as {string}", browser = false)]
async fn remember(world: &mut BrowserWorld, value: String, name: String) {
  world.set_var(name, value);
}

/// The value of a form control, or the text of anything else.
#[when("I remember {element} as {string}")]
async fn remember_element(world: &mut BrowserWorld, element: Element, name: String) {
  let value = element.locate(world)?.evaluate::<String>(
    "element => /^(input|select|textarea)$/.test(element.localName) ? element.value : element.innerText.trim()",
  );
  let value = value
    .await
    .map_err(|e| StepError::wrap(format!("read {element}"), &e))?;
  world.set_var(name, value);
}
