//! Filling in forms.

use ferridriver::Locator;
use ferridriver::options::{SelectOptionValue, WaitState};
use ferridriver_bdd_macros::when;

use crate::element::Element;
use crate::step::{DataTable, StepError};
use crate::world::BrowserWorld;

fn failed(what: impl std::fmt::Display) -> impl FnOnce(ferridriver::FerriError) -> StepError {
  move |error| StepError::wrap(what.to_string(), &error)
}

#[when("I fill {element} with {string}")]
async fn fill(world: &mut BrowserWorld, element: Element, value: String) {
  let fill = element.locate(world)?.fill(&value).await;
  fill.map_err(failed(format!("fill {element}")))?;
}

#[when("I fill {element} with:")]
async fn fill_with_text(world: &mut BrowserWorld, element: Element, docstring: Option<&str>) {
  let text = docstring.ok_or_else(|| StepError::from("the text to fill in has to follow the step"))?;
  let fill = element.locate(world)?.fill(text).await;
  fill.map_err(failed(format!("fill {element}")))?;
}

#[when("I clear {element}")]
async fn clear(world: &mut BrowserWorld, element: Element) {
  let clear = element.locate(world)?.clear().await;
  clear.map_err(failed(format!("clear {element}")))?;
}

/// One key at a time, for a field that answers to each.
#[when("I type {string} into {element}")]
async fn type_into(world: &mut BrowserWorld, text: String, element: Element) {
  let typed = element.locate(world)?.press_sequentially(&text).await;
  typed.map_err(failed(format!("type into {element}")))?;
}

#[when("I check {element}")]
async fn check(world: &mut BrowserWorld, element: Element) {
  let check = element.locate(world)?.check().await;
  check.map_err(failed(format!("check {element}")))?;
}

#[when("I uncheck {element}")]
async fn uncheck(world: &mut BrowserWorld, element: Element) {
  let uncheck = element.locate(world)?.uncheck().await;
  uncheck.map_err(failed(format!("uncheck {element}")))?;
}

#[when("I select {string} from {element}")]
async fn select(world: &mut BrowserWorld, option: String, element: Element) {
  let select = element.locate(world)?.select_option(choice(&[option])).await;
  select.map_err(failed(format!("select from {element}")))?;
}

#[when("I select these options from {element}:")]
async fn select_several(world: &mut BrowserWorld, element: Element, table: Option<&DataTable>) {
  let select = element.locate(world)?.select_option(choice(&cells(table)?)).await;
  select.map_err(failed(format!("select from {element}")))?;
}

#[when("I upload {string} to {element}")]
async fn upload(world: &mut BrowserWorld, file: String, element: Element) {
  attach(world, &element, &[file]).await?;
}

#[when("I upload these files to {element}:")]
async fn upload_several(world: &mut BrowserWorld, element: Element, table: Option<&DataTable>) {
  attach(world, &element, &cells(table)?).await?;
}

/// Every cell of a table that is a list.
pub(super) fn cells(table: Option<&DataTable>) -> Result<Vec<String>, StepError> {
  let table = table.ok_or_else(|| StepError::from("a table has to follow the step"))?;
  Ok(table.raw().iter().flatten().cloned().collect())
}

/// Options by what they say, or by value.
fn choice(options: &[String]) -> Vec<SelectOptionValue> {
  let options = options.iter();
  options
    .map(|option| SelectOptionValue::by_value_or_label(option.as_str()))
    .collect()
}

async fn attach(world: &BrowserWorld, element: &Element, files: &[String]) -> Result<(), StepError> {
  let paths: Vec<std::path::PathBuf> = files.iter().map(|file| world.resolve_io_path(file)).collect();
  let upload = element.locate(world)?.set_input_files(paths).await;
  upload.map_err(failed(format!("upload to {element}")))
}

/// A row for each field, its label and what to put in it.
#[when("I fill in the form:")]
async fn fill_form(world: &mut BrowserWorld, table: Option<&DataTable>) {
  let page = world.page()?.main_frame().locator("body");
  fill_fields(&page, table).await?;
}

/// The same, of one part of the page.
#[when("I fill in these fields in {element}:")]
async fn fill_form_in(world: &mut BrowserWorld, element: Element, table: Option<&DataTable>) {
  let within = element.locate(world)?;
  fill_fields(&within, table).await?;
}

async fn fill_fields(within: &Locator, table: Option<&DataTable>) -> Result<(), StepError> {
  let table = table.ok_or_else(|| StepError::from("a table of labels and values has to follow the step"))?;
  for row in table.raw() {
    let [label, value] = row.as_slice() else {
      return Err(StepError::from("each row is a label and a value"));
    };
    let control = within.get_by_label(crate::element::labelled(label)).into_locator();
    let hinted = within.get_by_placeholder(label.as_str()).exact(true).into_locator();
    let control = control.or(&hinted);
    fill_in(within, &control, value)
      .await
      .map_err(failed(format!("fill in \"{label}\"")))?;
  }
  Ok(())
}

/// Put `value` into the one of `labelled` that it is meant for: a field, if a
/// checkbox or a radio button has the same label.
async fn fill_in(within: &Locator, labelled: &Locator, value: &str) -> Result<(), ferridriver::FerriError> {
  labelled.first().wait_for().state(WaitState::Attached).await?;
  let field = labelled.and(within.frame().locator(crate::element::CONTROLS));
  let control = if field.count().await? == 0 { labelled } else { &field };
  put(&control.clone().strict(true), value).await
}

/// Put `value` into a control the way its kind takes it.
async fn put(control: &Locator, value: &str) -> Result<(), ferridriver::FerriError> {
  let kind: String = control
    .evaluate("element => element.localName === 'input' ? element.type : element.localName")
    .await?;
  match kind.as_str() {
    "select" => control.select_option(choice(&[value.to_string()])).await.map(|_| ()),
    "checkbox" | "radio" => {
      let on = matches!(
        value.to_ascii_lowercase().as_str(),
        "yes" | "true" | "on" | "checked" | "x"
      );
      control.set_checked(on).await
    },
    _ => control.fill(value).await,
  }
}
