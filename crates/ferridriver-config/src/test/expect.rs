//! The defaults of the matchers that need a browser, beside those of `expect` itself.

use serde::{Deserialize, Serialize};

use super::{ReadError, RunExpect, StringOrList, read_part};

/// The sections of an `expect` block that ferridriver's own matchers read, on both the config and
/// a project (`playwright/types/test.d.ts:184` and `:1131`). [`RunExpect`] has the others, and
/// keeps these as they are written.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MatcherDefaults {
  #[serde(rename = "toHaveScreenshot")]
  pub screenshot: ToHaveScreenshotConfig,
  #[serde(rename = "toMatchSnapshot")]
  pub snapshot: ToMatchSnapshotConfig,
  #[serde(rename = "toMatchAriaSnapshot")]
  pub aria_snapshot: ToMatchAriaSnapshotConfig,
}

impl MatcherDefaults {
  /// Read them out of `expect`, with the keys that nobody claims.
  ///
  /// # Errors
  ///
  /// When a value is not one that its key takes.
  pub fn read(expect: &RunExpect) -> Result<(Self, Vec<String>), ReadError> {
    read_part(&serde_json::Value::Object(expect.other.clone()))
  }

  /// Put them into `expect`.
  ///
  /// # Errors
  ///
  /// When a value has no JSON, such as a number that is not finite.
  pub fn write(&self, expect: &mut RunExpect) -> Result<(), serde_json::Error> {
    if let serde_json::Value::Object(own) = serde_json::to_value(self)? {
      expect.other.extend(own);
    }
    Ok(())
  }
}

/// Image format for `expect.toHaveScreenshot.type` (`"png" | "jpeg" | "webp"`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenshotFormat {
  #[default]
  Png,
  Jpeg,
  Webp,
}

impl ScreenshotFormat {
  #[must_use]
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Png => "png",
      Self::Jpeg => "jpeg",
      Self::Webp => "webp",
    }
  }

  /// Default file extension (including the leading dot) for unnamed screenshots.
  #[must_use]
  pub fn extension(self) -> &'static str {
    match self {
      Self::Png => ".png",
      Self::Jpeg => ".jpeg",
      Self::Webp => ".webp",
    }
  }
}

impl std::str::FromStr for ScreenshotFormat {
  type Err = String;

  fn from_str(s: &str) -> Result<Self, Self::Err> {
    match s {
      "png" => Ok(Self::Png),
      "jpeg" | "jpg" => Ok(Self::Jpeg),
      "webp" => Ok(Self::Webp),
      other => Err(format!(
        "Invalid screenshot type \"{other}\": expected \"png\", \"jpeg\", or \"webp\""
      )),
    }
  }
}

/// `expect.toHaveScreenshot` defaults. Every key but `mask` and
/// `maskColor` is Playwright's; the per-call option bag layers on top of
/// whatever is set here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ToHaveScreenshotConfig {
  pub threshold: Option<f64>,
  pub max_diff_pixels: Option<u32>,
  pub max_diff_pixel_ratio: Option<f64>,
  pub animations: Option<String>,
  pub caret: Option<String>,
  pub scale: Option<String>,
  /// Image format for captured screenshots (`"png" | "jpeg" | "webp"`).
  #[serde(rename = "type")]
  pub r#type: Option<ScreenshotFormat>,
  /// Stylesheet(s) applied before the screenshot. Relative entries are
  /// anchored to the directory of the config file that declared them
  /// (Playwright resolves against `configDir`).
  pub style_path: Option<StringOrList>,
  /// Consumed by the snapshot path resolver.
  pub path_template: Option<String>,
  /// Overrides `expect.timeout` for this matcher only.
  pub timeout: Option<u64>,
  /// Selectors masked in every screenshot, beside any a call masks.
  /// Playwright keeps `mask` out of config because a `Locator` does not
  /// serialize; a selector does, and dynamic regions (clocks, ads) are
  /// usually the same on every page of a suite.
  pub mask: Option<Vec<String>>,
  /// The masks' colour when a call names none.
  pub mask_color: Option<String>,
}

/// `expect.toMatchSnapshot` defaults (`types/test.d.ts:279`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ToMatchSnapshotConfig {
  pub threshold: Option<f64>,
  pub max_diff_pixels: Option<u32>,
  pub max_diff_pixel_ratio: Option<f64>,
}

/// `expect.toMatchAriaSnapshot` defaults (`types/test.d.ts:258`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ToMatchAriaSnapshotConfig {
  pub path_template: Option<String>,
  /// `contain` | `equal` | `deep-equal` — the `/children` property
  /// every template gets unless it declares its own.
  pub children: Option<String>,
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn to_have_screenshot_config_deserializes_type_webp() {
    let cfg: ToHaveScreenshotConfig = serde_json::from_value(serde_json::json!({
      "type": "webp",
      "threshold": 0.1
    }))
    .expect("deserialize config");
    assert_eq!(cfg.r#type, Some(ScreenshotFormat::Webp));
    assert_eq!(cfg.threshold, Some(0.1));
    assert_eq!(ScreenshotFormat::Webp.extension(), ".webp");
    assert_eq!(ScreenshotFormat::Png.extension(), ".png");
    assert_eq!(ScreenshotFormat::Jpeg.extension(), ".jpeg");
  }
}
