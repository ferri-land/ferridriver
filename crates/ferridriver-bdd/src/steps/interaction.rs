//! What a person does with what is on the page.

use ferridriver_bdd_macros::when;

use crate::element::Element;
use crate::step::StepError;

/// What a step was at when it failed.
fn doing(what: impl std::fmt::Display) -> impl FnOnce(ferridriver::FerriError) -> StepError {
  move |error| StepError::wrap(what.to_string(), &error)
}

#[when("I click {element}")]
async fn click(world: &mut BrowserWorld, element: Element) {
  let click = element.locate(world)?.click().await;
  click.map_err(doing(format!("click {element}")))?;
}

#[when("I double-click {element}")]
async fn double_click(world: &mut BrowserWorld, element: Element) {
  let click = element.locate(world)?.dblclick().await;
  click.map_err(doing(format!("double-click {element}")))?;
}

#[when("I right-click {element}")]
async fn right_click(world: &mut BrowserWorld, element: Element) {
  let click = element.locate(world)?.right_click().await;
  click.map_err(doing(format!("right-click {element}")))?;
}

#[when("I tap {element}")]
async fn tap(world: &mut BrowserWorld, element: Element) {
  let tap = element.locate(world)?.tap().await;
  tap.map_err(doing(format!("tap {element}")))?;
}

#[when("I hover over {element}")]
async fn hover(world: &mut BrowserWorld, element: Element) {
  let hover = element.locate(world)?.hover().await;
  hover.map_err(doing(format!("hover over {element}")))?;
}

#[when("I focus {element}")]
async fn focus(world: &mut BrowserWorld, element: Element) {
  let focus = element.locate(world)?.focus().await;
  focus.map_err(doing(format!("focus {element}")))?;
}

#[when("I scroll to {element}")]
async fn scroll_to(world: &mut BrowserWorld, element: Element) {
  let scroll = element.locate(world)?.scroll_into_view_if_needed().await;
  scroll.map_err(doing(format!("scroll to {element}")))?;
}

#[when("I drag {element} to {element}")]
async fn drag(world: &mut BrowserWorld, element: Element, target: Element) {
  let target_at = target.locate(world)?;
  let drag = element.locate(world)?.drag_to(&target_at).await;
  drag.map_err(doing(format!("drag {element} to {target}")))?;
}

#[when("I press {string}")]
async fn press(world: &mut BrowserWorld, key: String) {
  let press = world.page()?.keyboard().press(&key).await;
  press.map_err(doing(format!("press {key}")))?;
}

#[when("I press {string} in {element}")]
async fn press_in(world: &mut BrowserWorld, key: String, element: Element) {
  let press = element.locate(world)?.press(&key).await;
  press.map_err(doing(format!("press {key} in {element}")))?;
}
