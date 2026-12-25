//! `ClockJs`: `QuickJS` binding for `context.clock` / `page.clock`.
//!
//! Mirrors Playwright's `Clock` (`client/clock.ts`): `install`,
//! `fastForward`, `pauseAt`, `resume`, `runFor`, `setFixedTime`,
//! `setSystemTime`. Time arguments accept `number | string | Date`;
//! tick arguments accept `number | string` (`"mm:ss"` grammar parsed by
//! the core).

use std::sync::Arc;

use ferridriver::clock::{ClockTicks, ClockTime};
use ferridriver::context::BrowserContext;
use ferrijs::js::{Ctx, Opt, Value};

use crate::bindings::convert::FerriResultCtxExt;

#[ferrijs::class(rename = "Clock")]
pub struct ClockJs {
  inner: Arc<BrowserContext>,
}

impl ClockJs {
  #[must_use]
  pub fn new(inner: Arc<BrowserContext>) -> Self {
    Self { inner }
  }
}

/// Lower a JS `number | string | Date` into a core [`ClockTime`].
fn time_from_js<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> ferrijs::js::Result<ClockTime> {
  if let Some(n) = value.as_number() {
    return Ok(ClockTime::Millis(n));
  }
  if let Some(s) = value.as_string() {
    return Ok(ClockTime::Text(s.to_string()?));
  }
  if let Some(obj) = value.as_object()
    && let Ok(get_time) = obj.get::<_, ferrijs::js::Function<'js>>("getTime")
  {
    let ms: f64 = get_time.call((ferrijs::js::This(obj.clone()),))?;
    if ms.is_finite() {
      return Ok(ClockTime::Millis(ms));
    }
    return Err(crate::bindings::convert::throw_named(
      ctx,
      "Error",
      "Invalid date".to_string(),
    ));
  }
  Err(crate::bindings::convert::throw_named(
    ctx,
    "TypeError",
    "time: expected number, string, or Date".to_string(),
  ))
}

/// Lower a JS `number | string` into a core [`ClockTicks`].
fn ticks_from_js<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> ferrijs::js::Result<ClockTicks> {
  if let Some(n) = value.as_number() {
    return Ok(ClockTicks::Millis(n));
  }
  if let Some(s) = value.as_string() {
    return Ok(ClockTicks::Text(s.to_string()?));
  }
  Err(crate::bindings::convert::throw_named(
    ctx,
    "TypeError",
    "ticks: expected number or string".to_string(),
  ))
}

#[ferrijs::methods]
impl ClockJs {
  /// Playwright: `clock.install(options?: { time? })`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `options.time` is not a number, string or `Date`, an `Error` for
  /// an invalid `Date`, or the core error when the fake clock cannot be installed.
  #[js(rename = "install")]
  pub async fn install<'js>(&self, ctx: Ctx<'js>, options: Opt<Value<'js>>) -> ferrijs::js::Result<()> {
    let time = match options.0.and_then(ferrijs::js::Value::into_object) {
      Some(obj) => {
        let t: Value<'js> = obj.get("time")?;
        if t.is_undefined() || t.is_null() {
          None
        } else {
          Some(time_from_js(&ctx, &t)?)
        }
      },
      None => None,
    };
    let options = ferridriver::clock::ClockInstallOptions { time };
    self.inner.clock().install().options(options).await.into_js_with(&ctx)
  }

  /// Playwright: `clock.fastForward(ticks)`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `ticks` is neither a number nor a string, or the core error when
  /// the clock rejects it (a malformed `"mm:ss"` string included).
  #[js(rename = "fastForward")]
  pub async fn fast_forward<'js>(&self, ctx: Ctx<'js>, ticks: Value<'js>) -> ferrijs::js::Result<()> {
    let ticks = ticks_from_js(&ctx, &ticks)?;
    self.inner.clock().fast_forward(ticks).await.into_js_with(&ctx)
  }

  /// Playwright: `clock.pauseAt(time)`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `time` is not a number, string or `Date`, an `Error` for an
  /// invalid `Date`, or the core error when the clock rejects it.
  #[js(rename = "pauseAt")]
  pub async fn pause_at<'js>(&self, ctx: Ctx<'js>, time: Value<'js>) -> ferrijs::js::Result<()> {
    let time = time_from_js(&ctx, &time)?;
    self.inner.clock().pause_at(time).await.into_js_with(&ctx)
  }

  /// Playwright: `clock.resume()`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the clock cannot resume.
  #[js(rename = "resume")]
  pub async fn resume(&self, ctx: Ctx<'_>) -> ferrijs::js::Result<()> {
    self.inner.clock().resume().await.into_js_with(&ctx)
  }

  /// Playwright: `clock.runFor(ticks)`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `ticks` is neither a number nor a string, or the core error when
  /// the clock rejects it (a malformed `"mm:ss"` string included).
  #[js(rename = "runFor")]
  pub async fn run_for<'js>(&self, ctx: Ctx<'js>, ticks: Value<'js>) -> ferrijs::js::Result<()> {
    let ticks = ticks_from_js(&ctx, &ticks)?;
    self.inner.clock().run_for(ticks).await.into_js_with(&ctx)
  }

  /// Playwright: `clock.setFixedTime(time)`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `time` is not a number, string or `Date`, an `Error` for an
  /// invalid `Date`, or the core error when the clock rejects it.
  #[js(rename = "setFixedTime")]
  pub async fn set_fixed_time<'js>(&self, ctx: Ctx<'js>, time: Value<'js>) -> ferrijs::js::Result<()> {
    let time = time_from_js(&ctx, &time)?;
    self.inner.clock().set_fixed_time(time).await.into_js_with(&ctx)
  }

  /// Playwright: `clock.setSystemTime(time)`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` when `time` is not a number, string or `Date`, an `Error` for an
  /// invalid `Date`, or the core error when the clock rejects it.
  #[js(rename = "setSystemTime")]
  pub async fn set_system_time<'js>(&self, ctx: Ctx<'js>, time: Value<'js>) -> ferrijs::js::Result<()> {
    let time = time_from_js(&ctx, &time)?;
    self.inner.clock().set_system_time(time).await.into_js_with(&ctx)
  }
}
