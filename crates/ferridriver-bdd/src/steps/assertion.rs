//! What a person sees. Each waits until it is so.

use ferridriver::Locator;
use ferridriver::options::StringOrRegex;
use ferridriver_bdd_macros::then;
use ferridriver_test::expect::{expect, expect_poll};

use super::form::cells;
use crate::element::Element;
use crate::step::{DataTable, StepError};
use crate::world::BrowserWorld;

/// Where `text` can be seen. It may stand in several places.
fn seen(world: &BrowserWorld, text: &str, within: Option<&Element>) -> Result<Locator, StepError> {
  let text = match within {
    Some(within) => within.locate(world)?.get_by_text(text),
    None => world.page()?.main_frame().get_by_text(text),
  };
  Ok(text.into_locator().filter().visible(true).into_locator())
}

async fn should_see(world: &BrowserWorld, text: &str, within: Option<&Element>) -> Result<(), StepError> {
  let found = seen(world, text, within)?.first();
  expect(&found).to_be_visible().await.map_err(StepError::from)
}

/// Nowhere, not even in a second place.
async fn should_not_see(world: &BrowserWorld, text: &str, within: Option<&Element>) -> Result<(), StepError> {
  let found = seen(world, text, within)?;
  expect(&found).to_have_count(0).await.map_err(StepError::from)
}

#[then("I should see {string}")]
async fn see_text(world: &mut BrowserWorld, text: String) {
  should_see(world, &text, None).await?;
}

#[then("I should not see {string}")]
async fn see_no_text(world: &mut BrowserWorld, text: String) {
  should_not_see(world, &text, None).await?;
}

#[then("I should see {string} in {element}")]
async fn see_text_in(world: &mut BrowserWorld, text: String, element: Element) {
  should_see(world, &text, Some(&element)).await?;
}

#[then("I should not see {string} in {element}")]
async fn see_no_text_in(world: &mut BrowserWorld, text: String, element: Element) {
  should_not_see(world, &text, Some(&element)).await?;
}

#[then("I should see:")]
async fn see_all(world: &mut BrowserWorld, table: Option<&DataTable>) {
  for text in cells(table)? {
    should_see(world, &text, None).await?;
  }
}

#[then("I should see {element}")]
async fn see_element(world: &mut BrowserWorld, element: Element) {
  expect(&element.locate(world)?).to_be_visible().await?;
}

/// None of them, however many the phrase could mean.
#[then("I should not see {element}")]
async fn see_no_element(world: &mut BrowserWorld, element: Element) {
  let visible = element.locate(world)?.filter().visible(true).into_locator();
  expect(&visible).to_have_count(0).await?;
}

#[then("I should see {int} {elements}")]
async fn see_several(world: &mut BrowserWorld, count: usize, elements: Element) {
  let visible = elements.locate(world)?.filter().visible(true).into_locator();
  expect(&visible).to_have_count(count).await?;
}

#[ferridriver_bdd_macros::param_type(
  name = "state",
  regex = "enabled|disabled|checked|focused|empty|editable|read-only|required|invalid|expanded|collapsed|selected|pressed|in view"
)]
fn state(raw: &str) -> String {
  raw.to_string()
}

#[then("{element} should be {state}")]
async fn should_be(world: &mut BrowserWorld, element: Element, state: String) {
  be(&element.locate(world)?, &state, true).await?;
}

#[then("{element} should not be {state}")]
async fn should_not_be(world: &mut BrowserWorld, element: Element, state: String) {
  be(&element.locate(world)?, &state, false).await?;
}

async fn be(element: &Locator, state: &str, so: bool) -> Result<(), StepError> {
  let expected = || {
    let expected = expect(element);
    if so { expected } else { expected.not() }
  };
  let told = match state {
    "enabled" => expected().to_be_enabled().await,
    "disabled" => expected().to_be_disabled().await,
    "checked" => expected().to_be_checked().await,
    "focused" => expected().to_be_focused().await,
    "empty" => expected().to_be_empty().await,
    "editable" => expected().to_be_editable().await,
    "read-only" => expected().to_be_readonly().await,
    "in view" => expected().to_be_in_viewport().await,
    "required" => return matching(element, ":required, [aria-required=true]", so).await,
    "invalid" => return matching(element, ":user-invalid, [aria-invalid=true]", so).await,
    "expanded" => return matching(element, "[aria-expanded=true], details[open]", so).await,
    "collapsed" => return matching(element, "[aria-expanded=false], details:not([open])", so).await,
    "selected" => return matching(element, "[aria-selected=true], option:checked", so).await,
    "pressed" => return matching(element, "[aria-pressed=true]", so).await,
    other => return Err(StepError::from(format!("nothing can be {other}"))),
  };
  told.map_err(StepError::from)
}

/// Wait until `element` is, or is not, one of what `selector` selects.
async fn matching(element: &Locator, selector: &str, so: bool) -> Result<(), StepError> {
  let test = format!("element => element.matches({})", serde_json::Value::from(selector));
  let element = element.clone();
  let is = expect_poll(move || {
    let (element, test) = (element.clone(), test.clone());
    async move { element.evaluate::<bool>(&test).await.map_err(|e| e.to_string()) }
  });
  is.to_equal(Ok(so)).await.map_err(StepError::from)
}

#[then("{element} should contain {string}")]
async fn contain_text(world: &mut BrowserWorld, element: Element, text: String) {
  contain(&element.locate(world)?, &text, true).await?;
}

#[then("{element} should not contain {string}")]
async fn contain_no_text(world: &mut BrowserWorld, element: Element, text: String) {
  contain(&element.locate(world)?, &text, false).await?;
}

/// The text of a field is what is filled in.
async fn contain(element: &Locator, text: &str, so: bool) -> Result<(), StepError> {
  let field = element
    .evaluate::<bool>("element => element.matches('input, textarea')")
    .await;
  let expected = expect(element);
  let expected = if so { expected } else { expected.not() };
  let told = if field.unwrap_or(false) {
    let part = StringOrRegex::regex(regex::escape(text), "");
    expected.to_have_value(part).await
  } else {
    expected.to_contain_text(text).await
  };
  told.map_err(StepError::from)
}

/// The whole of its text.
#[then("{element} should have the text {string}")]
async fn have_text(world: &mut BrowserWorld, element: Element, text: String) {
  expect(&element.locate(world)?).to_have_text(text.as_str()).await?;
}

#[then("{element} should have the value {string}")]
async fn have_value(world: &mut BrowserWorld, element: Element, value: String) {
  expect(&element.locate(world)?).to_have_value(value.as_str()).await?;
}

/// A property as the browser computes it, for what a picture would show.
#[then("{element} should have the style {string} of {string}")]
async fn have_style(world: &mut BrowserWorld, element: Element, property: String, value: String) {
  expect(&element.locate(world)?)
    .to_have_css(&property, value.as_str())
    .await?;
}

/// What a form says is wrong with a field, as a screen reader is told.
#[then("{element} should have the error {string}")]
async fn have_error(world: &mut BrowserWorld, element: Element, error: String) {
  let found = element.locate(world)?;
  expect(&found).to_have_accessible_error_message(error.as_str()).await?;
}

#[then("{element} should have the description {string}")]
async fn have_description(world: &mut BrowserWorld, element: Element, description: String) {
  let found = element.locate(world)?;
  expect(&found)
    .to_have_accessible_description(description.as_str())
    .await?;
}

#[then("{element} should have these options:")]
async fn have_options(world: &mut BrowserWorld, element: Element, table: Option<&DataTable>) {
  let options = element.locate(world)?.locator("option, [role=option]");
  expect(&options).to_have_text(cells(table)?).await?;
}

/// The items of a list, in their order.
#[then("{element} should have these items:")]
async fn have_items(world: &mut BrowserWorld, element: Element, table: Option<&DataTable>) {
  let items = element.locate(world)?.get_by_role("listitem").into_locator();
  expect(&items).to_have_text(cells(table)?).await?;
}

/// The rows of a table on the page as those of one in a feature, which names
/// the columns it is about and leaves out the others.
#[then("{element} should have these rows:")]
async fn have_rows(world: &mut BrowserWorld, element: Element, table: Option<&DataTable>) {
  compare_rows(world, &element, table, true).await?;
}

/// At least these rows, in any order.
#[then("{element} should include these rows:")]
async fn include_rows(world: &mut BrowserWorld, element: Element, table: Option<&DataTable>) {
  compare_rows(world, &element, table, false).await?;
}

/// Its rows of cells, the text of each as it is seen.
const ROWS: &str = "table => {
  const text = cell => (cell.innerText ?? cell.textContent).replace(/\\s+/g, ' ').trim();
  const rows = table.rows ? [...table.rows] : [...table.querySelectorAll('[role=row]')];
  const cells = row => row.cells ? [...row.cells] : [...row.querySelectorAll('[role$=cell], [role$=header]')];
  return rows.map(row => cells(row).map(text)).filter(row => row.length);
}";

async fn compare_rows(
  world: &BrowserWorld,
  element: &Element,
  table: Option<&DataTable>,
  whole: bool,
) -> Result<(), StepError> {
  let expected = table
    .ok_or_else(|| StepError::from("the rows have to follow the step"))?
    .raw()
    .to_vec();
  let columns = expected.first().cloned().unwrap_or_default();
  let found = element.locate(world)?;
  let wanted = expected.clone();
  let poll = expect_poll(move || {
    let (found, columns, wanted) = (found.clone(), columns.clone(), wanted.clone());
    async move {
      let rows = found.evaluate::<Vec<Vec<String>>>(ROWS).await.ok()?;
      let mut shown = of_columns(&rows, &columns)?;
      if !whole {
        // What is there beside them is not asked about.
        shown = wanted.into_iter().filter(|row| shown.contains(row)).collect();
      }
      Some(shown)
    }
  });
  poll.to_equal(Some(expected)).await.map_err(StepError::from)
}

/// `rows` with the columns the first row calls `columns`, in that order.
fn of_columns(rows: &[Vec<String>], columns: &[String]) -> Option<Vec<Vec<String>>> {
  let header = rows.first()?;
  let places = columns
    .iter()
    .map(|column| header.iter().position(|name| name == column));
  let places: Vec<usize> = places.collect::<Option<_>>()?;
  let cell = |row: &Vec<String>, place: usize| row.get(place).cloned().unwrap_or_default();
  let rows = rows
    .iter()
    .map(|row| places.iter().map(|place| cell(row, *place)).collect());
  Some(rows.collect())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_table_is_compared_by_the_columns_that_are_named() {
    let row = |cells: &[&str]| cells.iter().map(ToString::to_string).collect::<Vec<_>>();
    let rows = [row(&["Item", "Price", "Count"]), row(&["Tea", "3", "2"]), row(&["Cup"])];
    assert_eq!(
      of_columns(&rows, &row(&["Count", "Item"])),
      Some(vec![row(&["Count", "Item"]), row(&["2", "Tea"]), row(&["", "Cup"])])
    );
    assert_eq!(of_columns(&rows, &row(&["Weight"])), None);
    assert_eq!(of_columns(&[], &row(&["Item"])), None);
  }
}
