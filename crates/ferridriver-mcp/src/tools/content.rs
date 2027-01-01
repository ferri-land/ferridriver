use crate::params::{EvaluateParams, ScreenshotParams_, SearchPageParams, SnapshotFormat, SnapshotParams};
use crate::server::{McpServer, cut};
use base64::Engine;
use ferridriver::content::{MarkdownOptions, Section, StructuredOptions};
use ferridriver::options::{ElementScreenshotOptions, ScreenshotOptions};
use ferridriver::snapshot::{Caller, SnapshotOptions};
use rmcp::{
  ErrorData,
  handler::server::wrapper::Parameters,
  model::{CallToolResult, ContentBlock},
  tool, tool_router,
};

/// Timeout for scoped element snapshots (ms).
const SCOPED_SNAPSHOT_TIMEOUT_MS: u64 = 5_000;

/// Characters of a value that `evaluate` answers with.
const EVALUATE_MAX_CHARS: usize = 32_000;

/// Default character budget for `snapshot` output when `max_chars` is omitted.
const DEFAULT_SNAPSHOT_MAX_CHARS: usize = 32_000;

/// Rows of each table in a structured snapshot.
const MAX_TABLE_ROWS: usize = 50;

#[tool_router(router = content_router, vis = "pub")]
impl McpServer {
  #[tool(
    name = "snapshot",
    title = "Page Snapshot",
    description = "Read the page: call it before acting. `format: 'aria'` (default) shows every text a \
    person can see and everything they can act on, in all frames, each thing with a ref: \
    `button \"Pay\" [ref=e12]`. Every tool and locator takes a ref as the selector `aria-ref=e12`. What \
    does not fit `max_chars` (default 32000) is counted, with the call that gets it. `selector` reads \
    one element, `interactive_only` only the controls, `track` only what changed since the last call \
    with that name. `format: 'markdown'` is for reading prose, `format: 'structured'` returns JSON \
    (metadata, links, tables, forms, or typed data by an `extract` spec); `main: true` leaves out menus, \
    footers and banners in both.",
    annotations(read_only_hint = true, open_world_hint = false)
  )]
  async fn snapshot(&self, Parameters(p): Parameters<SnapshotParams>) -> Result<CallToolResult, ErrorData> {
    self
      .on_page(p.session.as_opt(), async |page, s| {
        let format = p.format.unwrap_or_default();
        let selector = p.selector.as_deref().map(str::trim).filter(|sel| !sel.is_empty());
        let max_chars = p.max_chars.unwrap_or(DEFAULT_SNAPSHOT_MAX_CHARS);
        let url = page.url();

        let (tabs, mut body) = match format {
          SnapshotFormat::Structured => {
            let json = if let Some(spec) = p.extract {
              let data = match selector {
                Some(selector) => {
                  let element = page.locator(selector).first();
                  element.extract(spec).timeout(SCOPED_SNAPSHOT_TIMEOUT_MS).await
                },
                None => page.extract(spec).await,
              };
              data.and_then(|data| Ok(serde_json::to_string(&data)?))
            } else {
              let options = StructuredOptions {
                include: sections(p.include)?,
                selector: selector.map(str::to_owned),
                main: p.main,
                max_chars: Some(max_chars),
                max_table_rows: Some(MAX_TABLE_ROWS),
                timeout: Some(SCOPED_SNAPSHOT_TIMEOUT_MS),
                ..Default::default()
              };
              let extraction = page.extract_structured().options(options).await;
              extraction.and_then(|extraction| Ok(serde_json::to_string(&extraction)?))
            };
            (String::new(), json.map_err(Self::err)?)
          },
          SnapshotFormat::Markdown => {
            let options = MarkdownOptions {
              main: p.main,
              max_chars: Some(max_chars),
              timeout: Some(SCOPED_SNAPSHOT_TIMEOUT_MS),
              ..Default::default()
            };
            let markdown = async {
              match selector {
                Some(selector) => page
                  .locator(selector)
                  .markdown()
                  .options(options)
                  .await
                  .map_err(|e| Self::err(format!("snapshot selector '{selector}' did not match an element: {e}"))),
                None => page.markdown().options(options).await.map_err(Self::err),
              }
            };
            let (tabs, title, markdown) = tokio::join!(self.tabs_section(&s), page.title(), markdown);
            let heading = match selector {
              Some(sel) => format!("### Markdown (selector: {sel})"),
              None => "### Markdown".to_string(),
            };
            let (title, markdown) = (title.unwrap_or_default(), markdown?);
            (
              tabs,
              format!("### Page\n- URL: {url}\n- Title: {title}\n\n{heading}\n{markdown}"),
            )
          },
          SnapshotFormat::Aria => {
            let options = SnapshotOptions {
              selector: selector.map(str::to_owned),
              interactive_only: p.interactive_only.unwrap_or(false),
              depth: p.depth,
              track: p.track,
              offset: p.offset,
              end: p.end,
              max_chars: Some(max_chars),
              timeout: Some(SCOPED_SNAPSHOT_TIMEOUT_MS),
              asked_by: Caller::Tool,
            };
            let (view, tabs) = tokio::join!(page.snapshot_for_ai().options(options), self.tabs_section(&s));
            let view = view.map_err(|e| match selector {
              Some(sel) => Self::err(format!("snapshot selector '{sel}' did not match an element: {e}")),
              None => Self::err(e),
            })?;
            let text = match view.incremental {
              Some(changes) => format!("### Changes since last snapshot ({url})\n{changes}"),
              None if view.unchanged => format!("### No changes since last snapshot ({url})"),
              None => view.full,
            };
            (tabs, text)
          },
        };

        // The others kept to the budget themselves.
        if format == SnapshotFormat::Structured {
          body = truncate_snapshot_output(&body, max_chars);
        }

        let full = format!("{tabs}{body}");
        // Prose reads like something said to the agent, so it always comes marked.
        let wrapped = match format {
          SnapshotFormat::Aria => self.maybe_wrap_untrusted(&url, full),
          SnapshotFormat::Markdown | SnapshotFormat::Structured => self.frame_untrusted_text(&url, &full),
        };
        let hint = self.pending_annotations_hint(&s);
        Ok(self.ok_text(format!("{wrapped}{hint}")))
      })
      .await
  }

  #[tool(
    name = "screenshot",
    title = "Screenshot",
    description = "Capture the viewport, full page (`full_page`), or an element (`selector`) as a \
    base64 image and persist an artifact link. Costs more tokens than `snapshot`: use it for what the \
    snapshot says has no text (canvas, images, icons) and for layout. `marks: true` names each thing \
    that can be acted on by its ref.",
    annotations(read_only_hint = true, open_world_hint = false)
  )]
  async fn screenshot(&self, Parameters(p): Parameters<ScreenshotParams_>) -> Result<CallToolResult, ErrorData> {
    self
      .on_page(p.session.as_opt(), async |page, s| {
        let format = p.format.unwrap_or_default();
        let mime = format.mime();
        let marks = p.marks.unwrap_or(false);
        if marks && p.full_page == Some(true) {
          let reason = "marks: only what the window shows is marked, so leave out `full_page`";
          return Err(ErrorData::invalid_params(reason, None));
        }
        let capture = async {
          if let Some(sel) = &p.selector {
            let options = ElementScreenshotOptions {
              format: Some(format.into()),
              quality: p.quality,
              timeout: p.timeout,
              ..Default::default()
            };
            page.locator(sel).screenshot().options(options).await
          } else {
            let options = ScreenshotOptions {
              format: Some(format.into()),
              quality: p.quality,
              full_page: p.full_page,
              ..Default::default()
            };
            page.screenshot().options(options).await
          }
        };
        let bytes = if marks {
          page.with_refs_marked(capture).await
        } else {
          capture.await
        };
        let bytes = bytes.map_err(Self::err)?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let mut out = vec![ContentBlock::image(b64, mime)];
        let ext = format.extension();
        let stamp = std::time::SystemTime::now()
          .duration_since(std::time::UNIX_EPOCH)
          .map_or(0, |d| d.as_millis());
        let safe = s.replace([':', '/', '\\'], "_");
        let rel = format!("screenshots/{safe}-{stamp}.{ext}");
        if let Some(link) = self.persist_artifact(&rel, &bytes, mime).await {
          out.push(link);
        }
        Ok(CallToolResult::success(out))
      })
      .await
  }

  #[tool(
    name = "evaluate",
    title = "Evaluate JavaScript",
    description = "Evaluate a single JavaScript expression in page context (`document`, `window`) and \
    return its JSON-serialized result. Use for quick one-liners; use `run_script` for multi-step logic.",
    annotations(read_only_hint = false, open_world_hint = true)
  )]
  async fn evaluate(&self, Parameters(p): Parameters<EvaluateParams>) -> Result<CallToolResult, ErrorData> {
    self
      .on_page(p.session.as_opt(), async |page, _s| {
        let result = page
          .evaluate_serialized(
            p.expression.as_str(),
            ferridriver::protocol::SerializedArgument::default(),
            None,
          )
          .await
          .map_err(Self::err)?;
        let val = result.to_json_like().map_or_else(
          || result.as_string_lossy(),
          |v| serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string()),
        );
        let val = match cut(&val, EVALUATE_MAX_CHARS) {
          Some((kept, omitted)) => format!(
            "{kept}\n\n... [truncated: {omitted} chars omitted (limit: {EVALUATE_MAX_CHARS}). Select less in the \
             expression, or write all of it to a file with `run_script` and `artifacts.write`.]"
          ),
          None => val,
        };
        Ok(self.ok_text(self.maybe_wrap_untrusted(&page.url(), val)))
      })
      .await
  }

  #[tool(
    name = "search_page",
    title = "Search Page Text",
    description = "Search rendered page text for a literal or regex pattern, returning matches with \
    surrounding context. Supports `regex`, `case_sensitive`, `selector`, and `max_results`.",
    annotations(read_only_hint = true, open_world_hint = false)
  )]
  async fn search_page(&self, Parameters(p): Parameters<SearchPageParams>) -> Result<CallToolResult, ErrorData> {
    self
      .on_page(p.session.as_opt(), async |page, _s| {
        let opts = ferridriver::actions::SearchOptions {
          pattern: p.pattern.clone(),
          regex: p.regex.unwrap_or(false),
          case_sensitive: p.case_sensitive.unwrap_or(false),
          context_chars: p.context_chars.unwrap_or(150),
          scope: p.selector.clone(),
          max_results: p.max_results.unwrap_or(25),
        };
        let result = ferridriver::actions::search_page(&page, &opts)
          .await
          .map_err(Self::err)?;
        let formatted = ferridriver::actions::format_search_results(&result, &p.pattern);
        Ok(self.ok_text(self.maybe_wrap_untrusted(&page.url(), formatted)))
      })
      .await
  }
}

/// The sections a caller named.
fn sections(names: Option<Vec<String>>) -> Result<Option<Vec<Section>>, ErrorData> {
  names
    .map(|names| {
      serde_json::from_value(names.into()).map_err(|error| ErrorData::invalid_params(format!("include: {error}"), None))
    })
    .transpose()
}

/// Truncate a structured snapshot cleanly at a UTF-8 char boundary, appending a
/// footer that reports the omitted char count and suggests narrowing options.
#[must_use]
pub(crate) fn truncate_snapshot_output(text: &str, max_chars: usize) -> String {
  let Some((prefix, omitted)) = cut(text, max_chars) else {
    return text.to_string();
  };
  format!(
    "{prefix}\n\n... [truncated: {omitted} chars omitted (limit: {max_chars}). \
     Narrow it with `selector`, `main` or `include`, or raise `max_chars`.]"
  )
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn snapshot_params_deserialize_aria_markdown_and_structured_formats() -> Result<(), serde_json::Error> {
    let legacy: SnapshotParams = serde_json::from_value(json!({ "depth": 3, "track": "nav" }))?;
    assert_eq!(legacy.depth, Some(3));
    assert_eq!(legacy.track.as_deref(), Some("nav"));
    assert!(legacy.selector.is_none());
    assert!(legacy.interactive_only.is_none());
    assert!(legacy.max_chars.is_none());
    assert!(legacy.format.is_none());

    let extended: SnapshotParams = serde_json::from_value(json!({
      "selector": "main",
      "interactive_only": true,
      "max_chars": 2000,
      "format": "markdown"
    }))?;
    assert_eq!(extended.selector.as_deref(), Some("main"));
    assert_eq!(extended.interactive_only, Some(true));
    assert_eq!(extended.max_chars, Some(2000));
    assert_eq!(extended.format, Some(SnapshotFormat::Markdown));

    let aria: SnapshotParams = serde_json::from_value(json!({ "format": "aria" }))?;
    assert_eq!(aria.format, Some(SnapshotFormat::Aria));

    let structured: SnapshotParams = serde_json::from_value(json!({
      "format": "structured",
      "selector": "article",
      "max_chars": 8192
    }))?;
    assert_eq!(structured.format, Some(SnapshotFormat::Structured));
    assert_eq!(structured.selector.as_deref(), Some("article"));
    assert_eq!(structured.max_chars, Some(8192));

    let extraction: SnapshotParams = serde_json::from_value(json!({
      "format": "structured",
      "main": true,
      "include": ["links", "metadata"],
      "extract": { "title": "h1" }
    }))?;
    assert_eq!(extraction.main, Some(true));
    assert_eq!(extraction.extract, Some(json!({ "title": "h1" })));
    Ok(())
  }

  #[test]
  fn sections_are_those_the_core_knows() {
    let named = |names: &[&str]| sections(Some(names.iter().map(|&name| name.to_owned()).collect()));
    assert!(matches!(sections(None), Ok(None)));
    assert_eq!(
      named(&["links", "forms"]).ok().flatten(),
      Some(vec![Section::Links, Section::Forms])
    );
    assert!(named(&["everything"]).is_err());
  }

  #[test]
  fn truncate_snapshot_output_is_utf8_safe_and_includes_guidance_footer() {
    let short = "hello 世界";
    assert_eq!(truncate_snapshot_output(short, 8), short);
    assert_eq!(truncate_snapshot_output(short, 100), short);

    let multibyte = "αβγ—🚀日本語テスト";
    let truncated = truncate_snapshot_output(multibyte, 5);
    assert!(truncated.starts_with("αβγ—🚀\n\n... [truncated: 6 chars omitted (limit: 5)."));
    assert!(truncated.contains("`selector`"));
    assert!(truncated.contains("`include`"));
    assert!(truncated.contains("`max_chars`"));

    let zero = truncate_snapshot_output("abcdef", 0);
    assert!(zero.contains("6 chars omitted (limit: 0)"));
  }

  #[test]
  fn tool_router_folds_extract_structured_into_snapshot() {
    let router = McpServer::tool_router();
    assert!(
      router.get("extract_structured").is_none(),
      "standalone extract_structured tool must be removed"
    );

    let snap_tool = router.get("snapshot").expect("snapshot tool registered");
    assert_eq!(
      snap_tool.annotations.as_ref().and_then(|a| a.read_only_hint),
      Some(true)
    );
    let snap_props = snap_tool
      .input_schema
      .get("properties")
      .and_then(serde_json::Value::as_object)
      .expect("snapshot schema properties");
    for field in [
      "format",
      "selector",
      "max_chars",
      "interactive_only",
      "offset",
      "end",
      "track",
      "session",
    ] {
      assert!(snap_props.contains_key(field), "missing snapshot property '{field}'");
    }
    let schema_str = serde_json::to_string(&snap_tool.input_schema).expect("serialize snapshot schema");
    assert!(
      schema_str.contains("\"structured\""),
      "missing 'structured' format: {schema_str}"
    );
  }
}
