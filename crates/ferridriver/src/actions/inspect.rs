//! Page inspection: search, scroll position and console errors.

use super::{Answer, read_answer, rt_eval_str};
use crate::backend::AnyPage;
use crate::content::PageScript;
use crate::error::Result;
use crate::selectors;

// ─── Types ──────────────────────────────────────────────────────────────────

pub struct SearchOptions {
  pub pattern: String,
  pub regex: bool,
  pub case_sensitive: bool,
  pub context_chars: usize,
  pub scope: Option<String>,
  pub max_results: usize,
}

impl Default for SearchOptions {
  fn default() -> Self {
    Self {
      pattern: String::new(),
      regex: false,
      case_sensitive: false,
      context_chars: 150,
      scope: None,
      max_results: 25,
    }
  }
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchMatch {
  pub match_text: String,
  pub context: String,
  pub char_position: usize,
}

#[derive(Debug, serde::Deserialize)]
pub struct SearchResult {
  /// At most `max_results` of them.
  pub matches: Vec<SearchMatch>,
  /// Every match on the page.
  pub total: usize,
}

/// In whole pixels: a zoomed page scrolls by fractions of one.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrollInfo {
  pub scroll_y: i64,
  pub scroll_height: i64,
  pub viewport_height: i64,
}

// ─── Search Page ────────────────────────────────────────────────────────────

const SEARCH: PageScript = PageScript {
  object: "window.__fd",
  part: ".searchPage",
  source: selectors::MCP_SUPPORT_JS,
};

/// Search the text of the page, or of the element `scope` finds, for a pattern.
///
/// # Errors
///
/// Returns an error if JS evaluation fails, if the pattern is not a regular expression, or
/// if nothing matches `scope`.
pub async fn search_page(page: &crate::page::Page, opts: &SearchOptions) -> Result<SearchResult> {
  let call = |scope: &str| -> Result<String> {
    Ok(format!(
      "searchPage({}, {}, {}, {}, {scope}, {})",
      serde_json::to_string(&opts.pattern)?,
      opts.regex,
      opts.case_sensitive,
      opts.context_chars,
      opts.max_results
    ))
  };
  let scope = opts.scope.as_deref().map(str::trim).filter(|scope| !scope.is_empty());
  let answer = if let Some(scope) = scope {
    let element = page.locator(scope).first();
    if !scope.starts_with("aria-ref=") && element.count().await? == 0 {
      let reason = format!("No element matches \"{scope}\"");
      return Err(crate::error::FerriError::invalid_argument("selector", reason));
    }
    let call = call("root")?;
    let asked = element.ask_page("search", None, &SEARCH, |_| (call.clone(), true));
    asked.await?.1
  } else {
    page.inner().ensure_engine_injected().await?;
    crate::content::ask(&page.main_frame(), None, &SEARCH, &call("null")?, true).await?
  };
  read_answer::<Answer<SearchResult>>("searchPage", &answer)?.into_result()
}

/// Format search results into human-readable text.
#[must_use]
pub fn format_search_results(result: &SearchResult, pattern: &str) -> String {
  if result.total == 0 {
    return format!("No matches found for \"{pattern}\" on page.");
  }

  let mut lines = vec![format!(
    "Found {} match{} for \"{pattern}\" on page:\n",
    result.total,
    if result.total == 1 { "" } else { "es" }
  )];
  for (i, m) in result.matches.iter().enumerate() {
    lines.push(format!("[{}] {}", i + 1, m.context));
  }
  if result.matches.len() < result.total {
    lines.push(format!(
      "\n... showing {} of {} total. Increase max_results to see more.",
      result.matches.len(),
      result.total
    ));
  }
  lines.join("\n")
}

// ─── Scroll Info ────────────────────────────────────────────────────────────

/// Get current scroll position, page height, and viewport height.
///
/// # Errors
///
/// Returns an error if JS evaluation fails.
pub async fn scroll_info(page: &AnyPage) -> Result<ScrollInfo> {
  let fd = page.injected_script().await?;
  let answer = rt_eval_str(page, &format!("{fd}.scrollInfo()")).await?;
  read_answer("scrollInfo", &answer)
}
