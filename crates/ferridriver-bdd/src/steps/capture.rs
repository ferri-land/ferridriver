//! Pictures of a page, and what they cannot show.

use ferridriver_bdd_macros::{step, then};
use ferridriver_test::expect::{LocatorSnapshotMatchers as _, PageSnapshotMatchers as _, expect};

use crate::element::Element;
use crate::step::StepError;

/// Goes with the step in the report.
#[step("I take a screenshot")]
async fn screenshot(world: &mut BrowserWorld) {
  let picture = world.page()?.screenshot().full_page(true).await;
  let picture = picture.map_err(|e| StepError::wrap("take a screenshot", &e))?;
  world.attach("screenshot", "image/png", picture).await;
}

#[step("I take a screenshot of {element}")]
async fn screenshot_of(world: &mut BrowserWorld, element: Element) {
  let picture = element.locate(world)?.screenshot().await;
  let picture = picture.map_err(|e| StepError::wrap(format!("take a screenshot of {element}"), &e))?;
  world.attach("screenshot", "image/png", picture).await;
}

/// As it was when the picture `name` was taken, which the first run does.
#[then("the page should look like {string}")]
async fn page_looks_like(world: &mut BrowserWorld, name: String) {
  expect(world.page()?).to_have_screenshot(&picture_name(&name)).await?;
}

#[then("{element} should look like {string}")]
async fn element_looks_like(world: &mut BrowserWorld, element: Element, name: String) {
  let found = element.locate(world)?;
  expect(&found).to_have_screenshot(&picture_name(&name)).await?;
}

fn picture_name(name: &str) -> String {
  if name.contains('.') {
    name.to_string()
  } else {
    format!("{name}.png")
  }
}

/// What a screen reader is given, as an ARIA snapshot tells it.
#[then("{element} should have this structure:")]
async fn structure(world: &mut BrowserWorld, element: Element, docstring: Option<&str>) {
  let expected = docstring.ok_or_else(|| StepError::from("the snapshot has to follow the step"))?;
  let found = element.locate(world)?;
  expect(&found).to_match_aria_snapshot(expected).await?;
}

/// No violation of the accessibility rules axe checks.
#[then("the page should be accessible")]
async fn accessible(world: &mut BrowserWorld) {
  expect(world.page()?).to_be_accessible().await?;
}
