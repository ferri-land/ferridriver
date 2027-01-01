//! The snapshot matchers as a script calls them: options as it wrote them, and the running test
//! told of what came of it.

use std::time::Duration;

use crate::model::TestInfo;

/// Subject of a snapshot matcher, handed across the bridge as owned
/// core handles (no host-side values leave the host). Cloneable because
/// a screenshot matcher re-captures its subject while it retries.
#[derive(Clone)]
pub enum SnapshotTarget {
  Locator(ferridriver::Locator),
  Page(ferridriver::Page),
  /// `expect(string).toMatchSnapshot(...)` — the serialized value.
  Value(String),
}

/// What `toMatchAriaSnapshot` compares against: a template written in
/// the test, or one kept in a snapshot file (`{ name? }`).
#[derive(Debug, Clone)]
pub enum AriaExpectation {
  Template {
    yaml: String,
    at: Option<crate::snapshot::rebaseline::WrittenAt>,
  },
  File(crate::snapshot_path::SnapshotName),
}

/// `expect(string | Buffer).toMatchSnapshot(name?, options?)`, with `options` as the script wrote
/// them.
///
/// # Errors
///
/// The message of the assertion that failed.
pub fn expect_value(
  info: &TestInfo,
  received: &crate::snapshot::SnapshotValue,
  name: &crate::snapshot_path::SnapshotName,
  options: &serde_json::Value,
  is_not: bool,
) -> Result<(), String> {
  let defaults = ferridriver_expect::matcher_defaults_of(&info.expect).snapshot;
  let parsed = screenshot_options_from_json(options, false)?;
  let comparator = crate::comparator::ImageComparatorOptions {
    threshold: parsed.threshold.or(defaults.threshold),
    max_diff_pixels: parsed
      .max_diff_pixels
      .or_else(|| defaults.max_diff_pixels.map(u64::from)),
    max_diff_pixel_ratio: parsed.max_diff_pixel_ratio.or(defaults.max_diff_pixel_ratio),
    comparator: parsed.comparator,
  };
  let judged = super::match_value_snapshot(info, received, name, &comparator, is_not);
  let soft = info.record_snapshot(judged).map_err(|f| f.message)?;
  record_missing_baseline(info, soft);
  Ok(())
}

/// `toHaveScreenshot(name?, options?)`, with `options` as the script wrote them.
///
/// # Errors
///
/// The message of the assertion that failed.
pub async fn expect_screenshot(
  info: &TestInfo,
  target: SnapshotTarget,
  name: crate::snapshot_path::SnapshotName,
  options: serde_json::Value,
  is_not: bool,
) -> Result<(), String> {
  // Playwright layers the call's bag over `expect.toHaveScreenshot`
  // (`matchers/toMatchSnapshot.ts:121-127`), so a suite that sets a
  // threshold once in config gets it on every call that did not
  // name its own.
  let mut opts = screenshot_options_from_json(&options, info.ignore_snapshots)?
    .with_config_defaults(&ferridriver_expect::matcher_defaults_of(&info.expect).screenshot);
  // `timeout` on the call, else `expect.toHaveScreenshot.timeout`,
  // else the expect default — the window the capture retries in.
  let timeout = opts
    .timeout
    .unwrap_or_else(|| Duration::from_millis(info.expect.timeout_ms()));
  let default_ext = opts.r#type.map(crate::expect::locator::screenshot_format_extension);
  let resolved = info.resolve_snapshot_paths_with_extension(
    crate::snapshot_path::SnapshotKind::Screenshot,
    &name,
    true,
    default_ext,
  );
  if opts.r#type.is_none() {
    opts.r#type = crate::expect::locator::screenshot_format_from_path(&resolved.absolute_snapshot_path);
  }
  let paths = crate::snapshot::ScreenshotFiles::new(
    resolved.absolute_snapshot_path,
    &info.output_dir.join(&resolved.relative_output_path),
    resolved.relative_output_path.to_string_lossy().into_owned(),
  );
  let judged = crate::snapshot::judge_screenshot(&paths, &opts, info.update_snapshots, is_not, timeout, || {
    let target = target.clone();
    let opts = &opts;
    async move {
      match target {
        SnapshotTarget::Locator(locator) => crate::expect::locator::capture_with_options(&locator, opts).await,
        SnapshotTarget::Page(page) => crate::expect::locator::capture_page_with_options(&page, opts).await,
        SnapshotTarget::Value(_) => {
          Err(crate::model::TestFailure::msg("toHaveScreenshot applies to a locator or a page".to_string()).into())
        },
      }
    }
  })
  .await;
  let soft = info.record_snapshot(judged).map_err(|f| f.message)?;
  record_missing_baseline(info, soft);
  Ok(())
}

/// `toMatchAriaSnapshot(yaml, { timeout? })`.
///
/// # Errors
///
/// The assertion that failed.
pub async fn expect_aria(
  info: &TestInfo,
  target: SnapshotTarget,
  expected: AriaExpectation,
  is_not: bool,
  timeout_ms: Option<u64>,
) -> Result<(), ferridriver_expect::AssertionFailure> {
  let timeout = Duration::from_millis(timeout_ms.unwrap_or_else(|| info.expect.timeout_ms()));
  let refused = |message| ferridriver_expect::AssertionFailure::new(message, None);
  let locator = match &target {
    SnapshotTarget::Locator(locator) => locator.clone(),
    // Page-scoped `to.match.aria` matches against `document.body`.
    SnapshotTarget::Page(page) => page.locator("body"),
    SnapshotTarget::Value(_) => {
      return Err(refused(
        "toMatchAriaSnapshot applies to a locator or a page".to_string(),
      ));
    },
  };
  let updates = {
    use crate::config::UpdateSnapshotsMode::{All, Changed, Default, Missing, None};
    |yaml: &str| match info.update_snapshots {
      All => !is_not,
      Changed => true,
      Missing | Default => yaml.is_empty(),
      None => false,
    }
  };
  let template = match &expected {
    AriaExpectation::File(name) => crate::snapshot::AriaTemplate::File(name),
    AriaExpectation::Template { yaml, at } => crate::snapshot::AriaTemplate::Written { yaml, at: at.as_ref() },
  };
  let expected_yaml = match template {
    crate::snapshot::AriaTemplate::Written { yaml, .. } if !updates(yaml) => yaml.to_owned(),
    template => {
      let soft = crate::snapshot::match_aria(info, template, is_not, timeout, |template| {
        let locator = locator.clone();
        async move { locator.match_aria_snapshot(&template, is_not).await }
      })
      .await
      .map_err(|f| refused(f.message))?;
      record_missing_baseline(info, soft);
      return Ok(());
    },
  };
  if let SnapshotTarget::Page(page) = target {
    let mut e = ferridriver_expect::expect(&page).with_timeout(timeout);
    if is_not {
      e = e.not();
    }
    e.to_match_aria_snapshot(&expected_yaml).await
  } else {
    let mut e = ferridriver_expect::expect(&locator).with_timeout(timeout);
    if is_not {
      e = e.not();
    }
    e.to_match_aria_snapshot(&expected_yaml).await
  }
}

fn named<T: std::str::FromStr<Err = ferridriver::FerriError>>(
  options: &serde_json::Value,
  name: &str,
) -> Result<Option<T>, String> {
  let value = options.get(name).and_then(serde_json::Value::as_str);
  value
    .map(str::parse)
    .transpose()
    .map_err(|error: ferridriver::FerriError| error.to_string())
}

/// Lower the raw Playwright option bag into the runner's
/// [`crate::expect::ScreenshotMatcherOptions`].
fn screenshot_options_from_json(
  v: &serde_json::Value,
  ignore_snapshots: bool,
) -> Result<crate::expect::ScreenshotMatcherOptions, String> {
  use ferridriver::options::{AnimationsMode, CaretMode, ScreenshotScale};

  let f = |k: &str| v.get(k).and_then(serde_json::Value::as_f64);
  let s = |k: &str| v.get(k).and_then(serde_json::Value::as_str).map(str::to_string);
  // `SnapshotHelper`'s checks (`matchers/toMatchSnapshot.ts`).
  if f("maxDiffPixels").is_some_and(|n| n < 0.0) {
    return Err("`maxDiffPixels` option value must be non-negative integer".to_string());
  }
  if f("maxDiffPixelRatio").is_some_and(|r| !(0.0..=1.0).contains(&r)) {
    return Err("`maxDiffPixelRatio` option value must be between 0 and 1".to_string());
  }
  let comparator = s("_comparator")
    .map(|name| name.parse())
    .transpose()?
    .unwrap_or_default();
  let r#type = named(v, "type")?;
  let animations: Option<AnimationsMode> = named(v, "animations")?;
  let caret: Option<CaretMode> = named(v, "caret")?;
  let scale: Option<ScreenshotScale> = named(v, "scale")?;
  Ok(crate::expect::ScreenshotMatcherOptions {
    threshold: f("threshold"),
    max_diff_pixels: v.get("maxDiffPixels").and_then(serde_json::Value::as_u64),
    max_diff_pixel_ratio: f("maxDiffPixelRatio"),
    comparator,
    mask_color: s("maskColor"),
    animations: animations.map(|name| name.to_string()),
    caret: caret.map(|name| name.to_string()),
    scale: scale.map(|name| name.to_string()),
    r#type,
    style_path: match v.get("stylePath") {
      Some(serde_json::Value::String(one)) => vec![std::path::PathBuf::from(one)],
      Some(serde_json::Value::Array(many)) => many
        .iter()
        .filter_map(|e| e.as_str().map(std::path::PathBuf::from))
        .collect(),
      _ => Vec::new(),
    },
    timeout: v
      .get("timeout")
      .and_then(serde_json::Value::as_u64)
      .map(Duration::from_millis),
    clip: v.get("clip").map(|c| crate::expect::ScreenshotClip {
      x: c.get("x").and_then(serde_json::Value::as_f64).unwrap_or(0.0),
      y: c.get("y").and_then(serde_json::Value::as_f64).unwrap_or(0.0),
      width: c.get("width").and_then(serde_json::Value::as_f64).unwrap_or(0.0),
      height: c.get("height").and_then(serde_json::Value::as_f64).unwrap_or(0.0),
    }),
    // Playwright takes `Array<Locator>`; a Locator lowers to its
    // selector on the way through, and a bare selector string is
    // accepted too because that is what a TOML/JSON caller can write.
    mask: v.get("mask").and_then(serde_json::Value::as_array).map_or_default(|a| {
      a.iter()
        .filter_map(|m| match m {
          serde_json::Value::String(sel) => Some(sel.clone()),
          other => other
            .get("selector")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        })
        .collect()
    }),
    full_page: v.get("fullPage").and_then(serde_json::Value::as_bool),
    omit_background: v.get("omitBackground").and_then(serde_json::Value::as_bool),
    ignore: ignore_snapshots,
  })
}

/// A baseline written under `updateSnapshots: 'default'` fails the test
/// once it ends, and no retry can fix that.
fn record_missing_baseline(info: &TestInfo, soft: Option<String>) {
  if let Some(message) = soft {
    info.add_soft_error(crate::model::TestFailure::msg(message));
    info.forbid_retry();
  }
}
