//! The calls Playwright's Android driver answers, as
//! `server/dispatchers/androidDispatcher.ts` sends them. Each is one
//! method with the parameters it takes and what it answers with; the
//! timeout every call carries is added by [`crate::driver::Driver::send`].

use crate::driver::{AndroidDirection, AndroidElementInfo, AndroidSelector};

/// One method of the driver.
pub trait Call: serde::Serialize {
  const METHOD: &'static str;
  type Answer: serde::de::DeserializeOwned;
}

/// A point on the device's screen, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct ScreenPoint {
  pub x: f64,
  pub y: f64,
}

/// What [`Wait`] waits for beside a match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewState {
  Gone,
}

/// Until a view matches.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Wait<'a> {
  pub selector: &'a AndroidSelector,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub state: Option<ViewState>,
}

impl Call for Wait<'_> {
  const METHOD: &'static str = "wait";
  type Answer = serde::de::IgnoredAny;
}

/// A tap on a view.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Click<'a> {
  pub selector: &'a AndroidSelector,
  /// How long the tap is held, in milliseconds.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub duration: Option<f64>,
}

impl Call for Click<'_> {
  const METHOD: &'static str = "click";
  type Answer = serde::de::IgnoredAny;
}

/// A long tap on a view.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LongClick<'a> {
  pub selector: &'a AndroidSelector,
}

impl Call for LongClick<'_> {
  const METHOD: &'static str = "longClick";
  type Answer = serde::de::IgnoredAny;
}

/// Sets the text of a view.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fill<'a> {
  pub selector: &'a AndroidSelector,
  pub text: &'a str,
}

impl Call for Fill<'_> {
  const METHOD: &'static str = "fill";
  type Answer = serde::de::IgnoredAny;
}

/// Drags a view to a point.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drag<'a> {
  pub selector: &'a AndroidSelector,
  pub dest: ScreenPoint,
  /// Pixels per second.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub speed: Option<f64>,
}

impl Call for Drag<'_> {
  const METHOD: &'static str = "drag";
  type Answer = serde::de::IgnoredAny;
}

/// Flings a view.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fling<'a> {
  pub selector: &'a AndroidSelector,
  pub direction: AndroidDirection,
  /// Pixels per second.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub speed: Option<f64>,
}

impl Call for Fling<'_> {
  const METHOD: &'static str = "fling";
  type Answer = serde::de::IgnoredAny;
}

/// Pinches a view closed.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinchClose<'a> {
  pub selector: &'a AndroidSelector,
  /// A fraction of the view.
  pub percent: f64,
  /// Pixels per second.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub speed: Option<f64>,
}

impl Call for PinchClose<'_> {
  const METHOD: &'static str = "pinchClose";
  type Answer = serde::de::IgnoredAny;
}

/// Pinches a view open.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinchOpen<'a> {
  pub selector: &'a AndroidSelector,
  /// A fraction of the view.
  pub percent: f64,
  /// Pixels per second.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub speed: Option<f64>,
}

impl Call for PinchOpen<'_> {
  const METHOD: &'static str = "pinchOpen";
  type Answer = serde::de::IgnoredAny;
}

/// Scrolls a view.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scroll<'a> {
  pub selector: &'a AndroidSelector,
  pub direction: AndroidDirection,
  /// A fraction of the view.
  pub percent: f64,
  /// Pixels per second.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub speed: Option<f64>,
}

impl Call for Scroll<'_> {
  const METHOD: &'static str = "scroll";
  type Answer = serde::de::IgnoredAny;
}

/// Swipes a view.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Swipe<'a> {
  pub selector: &'a AndroidSelector,
  pub direction: AndroidDirection,
  /// A fraction of the view.
  pub percent: f64,
  /// Pixels per second.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub speed: Option<f64>,
}

impl Call for Swipe<'_> {
  const METHOD: &'static str = "swipe";
  type Answer = serde::de::IgnoredAny;
}

/// What a view is.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info<'a> {
  pub selector: &'a AndroidSelector,
}

impl Call for Info<'_> {
  const METHOD: &'static str = "info";
  type Answer = AndroidElementInfo;
}

/// A key press, wherever the focus is.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputPress {
  pub key_code: u32,
}

impl Call for InputPress {
  const METHOD: &'static str = "inputPress";
  type Answer = serde::de::IgnoredAny;
}

/// A tap on the screen.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputClick {
  pub point: ScreenPoint,
}

impl Call for InputClick {
  const METHOD: &'static str = "inputClick";
  type Answer = serde::de::IgnoredAny;
}

/// A swipe across the screen.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputSwipe<'a> {
  /// Where it starts, then the end of each segment.
  pub segments: &'a [ScreenPoint],
  /// Moves per segment.
  pub steps: u32,
}

impl Call for InputSwipe<'_> {
  const METHOD: &'static str = "inputSwipe";
  type Answer = serde::de::IgnoredAny;
}

/// A drag across the screen.
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputDrag {
  pub from: ScreenPoint,
  pub to: ScreenPoint,
  pub steps: u32,
}

impl Call for InputDrag {
  const METHOD: &'static str = "inputDrag";
  type Answer = serde::de::IgnoredAny;
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  fn sent<C: Call>(call: &C) -> (&'static str, serde_json::Value) {
    (C::METHOD, serde_json::to_value(call).unwrap())
  }

  fn save() -> (AndroidSelector, serde_json::Value) {
    let selector = AndroidSelector {
      text: Some("Save".into()),
      ..Default::default()
    };
    (selector, json!({ "text": "^Save$" }))
  }

  #[test]
  fn a_touch_on_a_view_is_what_upstream_sends() {
    let (save, view) = save();
    let selector = &save;
    let to = ScreenPoint { x: 3.0, y: 4.5 };
    let direction = AndroidDirection::Left;

    let state = Some(ViewState::Gone);
    assert_eq!(
      sent(&Wait { selector, state }),
      ("wait", json!({ "selector": view, "state": "gone" }))
    );
    assert_eq!(
      sent(&Click {
        selector,
        duration: None
      }),
      ("click", json!({ "selector": view }))
    );
    assert_eq!(
      sent(&Click {
        selector,
        duration: Some(50.0)
      }),
      ("click", json!({ "selector": view, "duration": 50.0 }))
    );
    assert_eq!(
      sent(&LongClick { selector }),
      ("longClick", json!({ "selector": view }))
    );
    assert_eq!(
      sent(&Fill { selector, text: "hi" }),
      ("fill", json!({ "selector": view, "text": "hi" }))
    );
    let speed = Some(900.0);
    assert_eq!(
      sent(&Drag {
        selector,
        dest: to,
        speed
      }),
      (
        "drag",
        json!({ "selector": view, "dest": { "x": 3.0, "y": 4.5 }, "speed": 900.0 })
      )
    );
    assert_eq!(
      sent(&Fling {
        selector,
        direction,
        speed: None
      }),
      ("fling", json!({ "selector": view, "direction": "left" }))
    );
    assert_eq!(sent(&Info { selector }), ("info", json!({ "selector": view })));
  }

  #[test]
  fn a_gesture_by_a_fraction_of_a_view_is_what_upstream_sends() {
    let (save, view) = save();
    let selector = &save;
    let direction = AndroidDirection::Left;
    let speed = Some(900.0);
    let percent = 0.5;
    let pinch = json!({ "selector": view, "percent": 0.5, "speed": 900.0 });
    assert_eq!(
      sent(&PinchClose {
        selector,
        percent,
        speed
      }),
      ("pinchClose", pinch.clone())
    );
    assert_eq!(
      sent(&PinchOpen {
        selector,
        percent,
        speed
      }),
      ("pinchOpen", pinch)
    );
    let travel = json!({ "selector": view, "direction": "left", "percent": 0.5, "speed": 900.0 });
    assert_eq!(
      sent(&Scroll {
        selector,
        direction,
        percent,
        speed
      }),
      ("scroll", travel.clone())
    );
    assert_eq!(
      sent(&Swipe {
        selector,
        direction,
        percent,
        speed
      }),
      ("swipe", travel)
    );
  }

  #[test]
  fn raw_input_is_what_upstream_sends() {
    let (from, to) = (ScreenPoint { x: 1.0, y: 2.0 }, ScreenPoint { x: 3.0, y: 4.5 });
    assert_eq!(
      sent(&InputPress { key_code: 4 }),
      ("inputPress", json!({ "keyCode": 4 }))
    );
    assert_eq!(
      sent(&InputClick { point: from }),
      ("inputClick", json!({ "point": { "x": 1.0, "y": 2.0 } }))
    );
    assert_eq!(
      sent(&InputSwipe {
        segments: &[from, to],
        steps: 5
      }),
      (
        "inputSwipe",
        json!({ "segments": [{ "x": 1.0, "y": 2.0 }, { "x": 3.0, "y": 4.5 }], "steps": 5 })
      )
    );
    assert_eq!(
      sent(&InputDrag { from, to, steps: 5 }),
      (
        "inputDrag",
        json!({ "from": { "x": 1.0, "y": 2.0 }, "to": { "x": 3.0, "y": 4.5 }, "steps": 5 })
      )
    );
  }
}
