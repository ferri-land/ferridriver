//! The time it is for the page.

use ferridriver::clock::ClockTicks;
use ferridriver_bdd_macros::{given, when};

use crate::step::StepError;

/// It goes on from there.
#[given("the time is {string}")]
async fn time_is(world: &mut BrowserWorld, time: String) {
  let install = world.context()?.clock().install().time(time.as_str()).await;
  install.map_err(|e| StepError::wrap(format!("set the time to {time}"), &e))?;
}

#[ferridriver_bdd_macros::param_type(name = "duration", regex = "[0-9]+ (?:second|minute|hour|day)s?")]
fn duration(raw: &str) -> String {
  raw.to_string()
}

/// `90 seconds` in milliseconds.
fn milliseconds(duration: &str) -> Option<f64> {
  let (count, unit) = duration.split_once(' ')?;
  let unit = match unit.trim_end_matches('s') {
    "second" => 1_000.0,
    "minute" => 60_000.0,
    "hour" => 3_600_000.0,
    "day" => 86_400_000.0,
    _ => return None,
  };
  Some(f64::from(count.parse::<u32>().ok()?) * unit)
}

/// For the page alone, and at once: timers that are due by then run.
#[when("{duration} pass(es)")]
async fn time_passes(world: &mut BrowserWorld, duration: String) {
  let ticks = milliseconds(&duration).ok_or_else(|| StepError::from(format!("{duration} is no length of time")))?;
  let pass = world.context()?.clock().run_for(ClockTicks::Millis(ticks)).await;
  pass.map_err(|e| StepError::wrap(format!("let {duration} pass"), &e))?;
}

#[cfg(test)]
mod tests {
  use super::milliseconds;

  #[test]
  fn a_length_of_time_is_a_number_of_units() {
    assert_eq!(milliseconds("1 second"), Some(1_000.0));
    assert_eq!(milliseconds("90 minutes"), Some(5_400_000.0));
    assert_eq!(milliseconds("99999999999999999 days"), None);
  }
}
