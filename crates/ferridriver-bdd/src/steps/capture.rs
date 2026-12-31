//! Pictures of a page, and what they cannot show.

use std::future::Future;

use ferridriver_bdd_macros::{step, then, when};
use ferridriver_test::expect::{LocatorSnapshotMatchers as _, PageSnapshotMatchers as _, expect, expect_poll};

use crate::element::Element;
use crate::step::StepError;

/// Goes with the step in the report.
#[step("I take a screenshot")]
async fn screenshot(world: &mut BrowserWorld) {
  let picture = world.page()?.screenshot().full_page(true).await;
  let picture = picture.map_err(|e| StepError::wrap("take a screenshot", &e))?;
  world.attach("screenshot", "image/png", picture);
}

#[step("I take a screenshot of {element}")]
async fn screenshot_of(world: &mut BrowserWorld, element: Element) {
  let picture = element.locate(world)?.screenshot().await;
  let picture = picture.map_err(|e| StepError::wrap(format!("take a screenshot of {element}"), &e))?;
  world.attach("screenshot", "image/png", picture);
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

/// Goes with the step in the report.
#[step("I take the page as Markdown")]
async fn markdown(world: &mut BrowserWorld) {
  let markdown = world.page()?.markdown().await;
  let markdown = markdown.map_err(|e| StepError::wrap("take the page as Markdown", &e))?;
  world.attach("page.md", "text/markdown", markdown.into_bytes());
}

/// Somewhere in it, as Markdown.
#[then("the page should read:")]
async fn page_reads(world: &mut BrowserWorld, docstring: Option<&str>) {
  let page = world.page()?.clone();
  reads(docstring, move || page.markdown().into_future()).await?;
}

/// Somewhere in it, as Markdown.
#[then("{element} should read:")]
async fn element_reads(world: &mut BrowserWorld, element: Element, docstring: Option<&str>) {
  let found = element.locate(world)?;
  reads(docstring, move || found.markdown().into_future()).await?;
}

/// Waits until what `read` answers with has the text of the step.
async fn reads<F>(docstring: Option<&str>, read: impl Fn() -> F) -> Result<(), StepError>
where
  F: Future<Output = ferridriver::error::Result<String>>,
{
  let expected = docstring.ok_or_else(|| StepError::from("the Markdown has to follow the step"))?;
  let expected = expected.trim().to_owned();
  let wanted = expected.clone();
  let poll = expect_poll(move || {
    let (markdown, wanted) = (read(), wanted.clone());
    async move {
      let markdown = markdown.await.map_err(|e| e.to_string())?;
      // All of it when the text is not there, for the failure to show.
      Ok::<_, String>(if markdown.contains(&wanted) { wanted } else { markdown })
    }
  });
  poll.to_equal(Ok(expected)).await.map_err(StepError::from)
}

/// By a spec of `page.extract()`, kept as JSON.
#[when("I remember this data of the page as {string}:")]
async fn remember_data(world: &mut BrowserWorld, name: String, docstring: Option<&str>) {
  let spec = super::json::parse(docstring)?;
  let data = world.page()?.extract(spec).await;
  let data = data.map_err(|e| StepError::wrap("read the data of the page", &e))?;
  let data = match data {
    serde_json::Value::String(text) => text,
    data => data.to_string(),
  };
  world.set_var(name, data);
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
