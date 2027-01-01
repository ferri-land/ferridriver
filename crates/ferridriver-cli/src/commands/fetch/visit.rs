//! One visit of a page: load it, wait until it is ready, and read all that was asked.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use ferridriver::Page;
use ferridriver::content::{
  ExtractOptions, ExtractSpec, ExtractedTable, LinkStyle, Section, StructuredExtraction, StructuredOptions,
};
use ferridriver::error::FerriError;
use ferridriver::event;
use ferridriver::http_client::HttpClient;
use ferridriver::options::{LoadState, PdfOptions};
use reqwest::Url;
use tokio::time::Instant;

use super::sink::{Answer, Content, Failure, name_of};
use crate::cli::{Consent, FetchArgs, Links, Output, Ready};

pub(super) const SETTLE_JS: &str = include_str!("settle.js");
pub(super) const SCROLL_JS: &str = include_str!("scroll.js");
pub(super) const CONSENT_JS: &str = include_str!("consent.js");

/// How long a page has to stay as it is to count as settled, and how long that is waited for.
const QUIET: Duration = Duration::from_millis(100);
const SETTLE: Duration = Duration::from_secs(5);
/// How long to wait when a host says no more than that it is too much.
const HELD: Duration = Duration::from_secs(5);
const LONGEST_HELD: Duration = Duration::from_secs(120);

/// What to do with every page.
pub(super) struct Plan {
  pub outputs: Vec<Output>,
  pub extract: Option<ExtractSpec>,
  pub next: Option<String>,
  pub pages: usize,
  /// How text is read, whichever outputs are made of it.
  pub reading: StructuredOptions,
  pub prefer_markdown: bool,
  pub single_page: bool,
  pub full_page: bool,
  pub ready: Ready,
  pub wait_for: Option<String>,
  pub scroll: Option<usize>,
  pub consent: Consent,
  pub timeout: Duration,
}

impl Plan {
  pub(super) fn of(args: &FetchArgs, extract: Option<ExtractSpec>) -> Self {
    let mut outputs = args.outputs.clone();
    outputs.sort_unstable_by_key(|output| *output as u8);
    outputs.dedup();
    Self {
      outputs,
      extract,
      next: args.next.clone(),
      pages: args.pages,
      reading: StructuredOptions {
        selector: args.selector.clone(),
        main: Some(args.main),
        links: Some(match args.links {
          Links::Inline => LinkStyle::Inline,
          Links::Reference => LinkStyle::Reference,
          Links::None => LinkStyle::None,
        }),
        images: Some(!args.no_images),
        collapsed: Some(args.collapsed),
        max_chars: args.max_chars,
        ..StructuredOptions::default()
      },
      prefer_markdown: args.prefer_markdown,
      single_page: args.single_page,
      full_page: args.full_page,
      // Without its scripts a page never changes, nor would what waits for that ever end.
      ready: if args.no_js && args.wait_until == Ready::Settled {
        Ready::Load
      } else {
        args.wait_until
      },
      wait_for: args.wait_for.clone(),
      scroll: args.scroll,
      consent: args.consent,
      timeout: Duration::from_millis(args.timeout),
    }
  }

  /// Whether what is asked for shows how the page looks.
  pub(super) fn draws(&self) -> bool {
    self
      .outputs
      .iter()
      .any(|output| matches!(output, Output::Pdf | Output::Screenshot))
  }

  pub(super) fn extraction(&self, timeout: u64) -> ExtractOptions {
    ExtractOptions {
      next: self.next.clone(),
      pages: self.next.is_some().then_some(self.pages),
      timeout: Some(timeout),
    }
  }

  pub(super) fn structured(&self, timeout: u64) -> StructuredOptions {
    StructuredOptions {
      include: Some(self.sections()),
      timeout: Some(timeout),
      ..self.reading.clone()
    }
  }

  fn sections(&self) -> Vec<Section> {
    let section = |output: &Output| {
      Some(match output {
        Output::Markdown => Section::Markdown,
        Output::Text => Section::Text,
        Output::Links => Section::Links,
        Output::Images => Section::Images,
        Output::Tables | Output::Csv => Section::Tables,
        Output::Metadata => Section::Metadata,
        Output::Forms => Section::Forms,
        Output::Aria => Section::Aria,
        Output::Html | Output::Pdf | Output::Screenshot => return None,
      })
    };
    self.outputs.iter().filter_map(section).collect()
  }
}

/// Why a visit came to nothing, and whether another may do better.
pub(super) struct Failed {
  pub failure: Failure,
  pub again: Again,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Again {
  Never,
  Soon,
  /// After the time the host asked for.
  After(Duration),
}

impl Failed {
  pub(super) fn new(kind: &'static str, message: impl Into<String>, again: Again) -> Self {
    Self {
      failure: Failure {
        kind,
        message: message.into(),
      },
      again,
    }
  }

  fn of(error: &FerriError) -> Self {
    let message = error.to_string();
    let first = message.lines().next().unwrap_or_default().to_owned();
    if error.is_timeout_error() {
      Self::new("timeout", first, Again::Soon)
    } else if matches!(
      error,
      FerriError::InvalidArgument { .. }
        | FerriError::InvalidSelector { .. }
        | FerriError::Unsupported(_)
        | FerriError::Unavailable(_)
    ) {
      Self::new("extract", first, Again::Never)
    } else if matches!(error, FerriError::Navigation { .. }) {
      // A name that does not resolve will not the next time either, and a file is no page.
      let lasting = [
        "ERR_NAME_NOT_RESOLVED",
        "ERR_INVALID_URL",
        "ERR_FILE_NOT_FOUND",
        "Download is starting",
        "ERR_CERT",
      ];
      let again = if lasting.iter().any(|sign| first.contains(sign)) {
        Again::Never
      } else {
        Again::Soon
      };
      Self::new("navigation", first, again)
    } else {
      Self::new("browser", first, Again::Soon)
    }
  }
}

impl From<FerriError> for Failed {
  fn from(error: FerriError) -> Self {
    Self::of(&error)
  }
}

/// Counts the requests for data that are still out.
struct Pending {
  count: Arc<AtomicUsize>,
  /// Whether the page asked for data at all, which it means to show.
  asked: Arc<AtomicBool>,
  page: Page,
  listeners: Vec<ferridriver::events::ListenerId>,
}

impl Pending {
  fn watch(page: &Page) -> Self {
    let count = Arc::new(AtomicUsize::new(0));
    let counts =
      |request: &ferridriver::network::Request| matches!(request.resource_type(), "fetch" | "xhr" | "script");
    let asked = Arc::new(AtomicBool::new(false));
    let (started, asks) = (Arc::clone(&count), Arc::clone(&asked));
    let begin = page.on(event::Request, move |request| {
      if counts(&request) {
        started.fetch_add(1, Ordering::Relaxed);
        asks.fetch_or(request.resource_type() != "script", Ordering::Relaxed);
      }
    });
    let ended = |count: Arc<AtomicUsize>| {
      move |request: ferridriver::network::Request| {
        if counts(&request) {
          // One that began before this watched must not count below none.
          let _ = count.try_update(Ordering::Relaxed, Ordering::Relaxed, |count| count.checked_sub(1));
        }
      }
    };
    let finish = page.on(event::RequestFinished, ended(Arc::clone(&count)));
    let fail = page.on(event::RequestFailed, ended(Arc::clone(&count)));
    Self {
      count,
      asked,
      page: page.clone(),
      listeners: vec![begin, finish, fail],
    }
  }

  /// Something was done to the page that it may only answer in a while.
  fn expect_more(&self) {
    self.asked.store(true, Ordering::Relaxed);
  }

  fn any(&self) -> bool {
    self.count.load(Ordering::Relaxed) > 0
  }
}

impl Drop for Pending {
  fn drop(&mut self) {
    for listener in self.listeners.drain(..) {
      self.page.off(listener);
    }
  }
}

/// Wait until the page's requests for data are answered and it stops changing.
async fn settle(page: &Page, pending: &Pending, deadline: Instant) -> Result<(), FerriError> {
  let until = deadline.min(Instant::now() + SETTLE);
  loop {
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
      return Ok(());
    }
    if pending.any() {
      tokio::time::sleep(Duration::from_millis(10).min(left)).await;
      continue;
    }
    let ask = serde_json::json!({ "quiet": millis(QUIET), "most": millis(left), "waits": pending.asked.load(Ordering::Relaxed) });
    match page.evaluate::<bool>(SETTLE_JS).arg(&ask).await {
      Ok(true) if !pending.any() => return Ok(()),
      // The page went on to another, which settles in its turn.
      Err(FerriError::Detached(_)) => {
        page.wait_for_load_state().timeout(millis(left)).await?;
      },
      Ok(_) => {},
      Err(error) => return Err(error),
    }
  }
}

pub(super) fn millis(duration: Duration) -> u64 {
  u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

pub(super) async fn visit(page: &Page, url: &Url, plan: &Plan) -> Result<Answer, Failed> {
  let started = Instant::now();
  let deadline = started + plan.timeout;
  let left = || {
    millis(
      deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1)),
    )
  };
  let pending = Pending::watch(page);
  let state = match plan.ready {
    Ready::Settled | Ready::Load => LoadState::Load,
    Ready::Domcontentloaded => LoadState::DomContentLoaded,
    Ready::Networkidle => LoadState::NetworkIdle,
  };
  let response = page.goto(url.as_str()).wait_until(state).timeout(left()).await?;
  let status = response.as_ref().map(ferridriver::network::Response::status);
  if let (Some(response), Some(429 | 503)) = (&response, status) {
    let told = response
      .headers()
      .get("retry-after")
      .and_then(|after| retry_after(after));
    let wait = told.unwrap_or(HELD).min(LONGEST_HELD);
    return Err(Failed::new(
      "http",
      format!("HTTP {}", response.status()),
      Again::After(wait),
    ));
  }
  if plan.ready == Ready::Settled {
    settle(page, &pending, deadline).await?;
  }
  if plan.consent != Consent::Keep && press_consent(page, plan.consent, deadline).await? {
    pending.expect_more();
    settle(page, &pending, deadline).await?;
  }
  if let Some(selector) = &plan.wait_for {
    page.locator(selector).first().wait_for().timeout(left()).await?;
    if plan.ready == Ready::Settled {
      settle(page, &pending, deadline).await?;
    }
  }
  if let Some(screens) = plan.scroll {
    scroll(page, &pending, screens, deadline).await?;
  }
  let final_url = page.url();
  let reading = Reading {
    status: status.unwrap_or_default(),
    final_url,
    ..read(page, plan, deadline).await?
  };
  Ok(reading.into_answer(url, plan, started.elapsed()))
}

/// What was read, before it is put under the names it was asked by.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Reading {
  pub status: u16,
  pub final_url: String,
  pub said: StructuredExtraction,
  pub html: Option<String>,
  #[serde(deserialize_with = "from_base64")]
  pub pdf: Option<Vec<u8>>,
  #[serde(deserialize_with = "from_base64")]
  pub screenshot: Option<Vec<u8>>,
  pub data: Option<serde_json::Value>,
}

fn from_base64<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<u8>>, D::Error> {
  use base64::Engine as _;
  use serde::Deserialize as _;
  Option::<String>::deserialize(deserializer)?
    .map(|text| {
      base64::engine::general_purpose::STANDARD
        .decode(text)
        .map_err(serde::de::Error::custom)
    })
    .transpose()
}

impl Reading {
  pub(super) fn into_answer(mut self, url: &Url, plan: &Plan, taken: Duration) -> Answer {
    let title = std::mem::take(&mut self.said.title);
    let mut contents = Vec::with_capacity(plan.outputs.len() + 1);
    for &output in &plan.outputs {
      let content = match output {
        Output::Markdown => Content::Text(self.said.markdown.take().unwrap_or_default()),
        Output::Text => Content::Text(self.said.text.take().unwrap_or_default()),
        Output::Aria => Content::Text(self.said.aria_summary.take().unwrap_or_default()),
        Output::Html => Content::Text(self.html.take().unwrap_or_default()),
        Output::Pdf => Content::Bytes(self.pdf.take().unwrap_or_default()),
        Output::Screenshot => Content::Bytes(self.screenshot.take().unwrap_or_default()),
        Output::Links => Content::Json(json(&self.said.links)),
        Output::Images => Content::Json(json(&self.said.images)),
        Output::Forms => Content::Json(json(&self.said.forms)),
        Output::Tables => Content::Json(json(&self.said.tables)),
        Output::Csv => {
          let tables = self.said.tables.iter().flatten().map(ExtractedTable::to_csv);
          Content::Text(tables.collect::<Vec<_>>().join("\r\n"))
        },
        Output::Metadata => {
          let mut metadata = json(&self.said.metadata);
          metadata["title"] = title.as_str().into();
          Content::Json(metadata)
        },
      };
      contents.push((name_of(output), content));
    }
    contents.extend(self.data.map(|data| ("data", Content::Json(data))));
    // A file and a `data:` page have none.
    let status = Some(self.status).filter(|status| *status > 0);
    Answer {
      url: url.to_string(),
      final_url: Some(self.final_url).filter(|at| at != url.as_str() && !at.is_empty()),
      status,
      title,
      error: status.filter(|status| *status >= 400).map(|status| Failure {
        kind: "http",
        message: format!("HTTP {status}"),
      }),
      ms: millis(taken),
      contents,
    }
  }
}

async fn read(page: &Page, plan: &Plan, deadline: Instant) -> Result<Reading, FerriError> {
  let left = || {
    millis(
      deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1)),
    )
  };
  let has = |output| plan.outputs.contains(&output);
  let element = plan
    .reading
    .selector
    .as_ref()
    .map(|selector| page.locator(selector).first());
  let mut reading = Reading::default();
  let structured = plan.structured(left());
  if structured.include.as_ref().is_some_and(Vec::is_empty) {
    reading.said.title = page.title().await?;
  } else {
    reading.said = page.extract_structured().options(structured).await?;
  }
  if has(Output::Html) {
    reading.html = Some(match &element {
      Some(element) => element.evaluate::<String>("element => element.outerHTML").await?,
      None => page.content().include_shadow(true).await?,
    });
  }
  if has(Output::Pdf) {
    let options = PdfOptions {
      print_background: Some(true),
      single_page: Some(plan.single_page),
      outline: Some(true),
      tagged: Some(true),
      ..PdfOptions::default()
    };
    reading.pdf = Some(page.pdf().options(options).await?);
  }
  if has(Output::Screenshot) {
    reading.screenshot = Some(match &element {
      Some(element) => element.screenshot().timeout(left()).await?,
      None => page.screenshot().full_page(plan.full_page).await?,
    });
  }
  // Last, since it may go on to the next pages.
  if let Some(spec) = &plan.extract {
    reading.data = Some(match element.filter(|_| plan.next.is_none()) {
      Some(element) => element.extract(spec.clone()).timeout(left()).await?,
      None => page.extract(spec.clone()).options(plan.extraction(left())).await?,
    });
  }
  Ok(reading)
}

fn json(value: &impl serde::Serialize) -> serde_json::Value {
  serde_json::to_value(value).unwrap_or_default()
}

async fn press_consent(page: &Page, consent: Consent, deadline: Instant) -> Result<bool, FerriError> {
  let answer = if consent == Consent::Accept { "accept" } else { "reject" };
  // Such banners like to come after the page.
  let until = deadline.min(Instant::now() + Duration::from_secs(2));
  loop {
    for frame in page.frames() {
      match frame.evaluate::<Option<String>>(CONSENT_JS).arg(answer).await {
        Ok(Some(said)) => {
          tracing::debug!(%said, "pressed a button of a consent banner");
          return Ok(true);
        },
        Ok(None) => {},
        // A frame may go while it is asked.
        Err(error) => tracing::debug!(%error, "a frame was not asked for consent"),
      }
    }
    if Instant::now() >= until {
      return Ok(false);
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
  }
}

async fn scroll(page: &Page, pending: &Pending, screens: usize, deadline: Instant) -> Result<(), FerriError> {
  let mut ends = 0;
  for _ in 0..screens {
    if Instant::now() >= deadline {
      break;
    }
    pending.expect_more();
    let ended: bool = page.evaluate(SCROLL_JS).await?;
    settle(page, pending, deadline).await?;
    // The end is one only when nothing more came for it.
    ends = if ended { ends + 1 } else { 0 };
    if ends > 1 {
      break;
    }
  }
  Ok(())
}

/// Seconds, or a date.
fn retry_after(value: &str) -> Option<Duration> {
  if let Ok(seconds) = value.trim().parse::<u64>() {
    return Some(Duration::from_secs(seconds));
  }
  let at = httpdate::parse_http_date(value.trim()).ok()?;
  at.duration_since(std::time::SystemTime::now()).ok()
}

/// The page's own Markdown, when the site has it: asked for by its media type, or named
/// by the page.
pub(super) async fn offered_markdown(client: &HttpClient, url: &Url, timeout: Duration) -> Option<Answer> {
  let started = Instant::now();
  let answer = client
    .get(url.as_str())
    .headers([("Accept", "text/markdown, text/html;q=0.5")])
    .timeout(millis(timeout))
    .fail_on_status_code(false)
    .await
    .ok()?;
  let is_markdown = |kind: Option<String>| {
    kind.is_some_and(|kind| kind.starts_with("text/markdown") || kind.starts_with("text/x-markdown"))
  };
  if !(200..300).contains(&answer.status()) {
    return None;
  }
  let (status, text) = if is_markdown(answer.header("content-type")) {
    (answer.status(), answer.text().ok()?)
  } else {
    let named = url.join(&alternate(&answer.text().ok()?)?).ok()?;
    // Another site's is not this page's to give.
    if named.origin() != url.origin() {
      return None;
    }
    let answer = client.get(named.as_str()).timeout(millis(timeout)).await.ok()?;
    let plain = answer
      .header("content-type")
      .is_some_and(|kind| kind.starts_with("text/plain"));
    if !(200..300).contains(&answer.status()) || !(plain || is_markdown(answer.header("content-type"))) {
      return None;
    }
    (answer.status(), answer.text().ok()?)
  };
  Some(Answer {
    url: url.to_string(),
    final_url: None,
    status: Some(status),
    title: String::new(),
    error: None,
    ms: millis(started.elapsed()),
    contents: vec![("markdown", Content::Text(text))],
  })
}

/// Where `<link rel="alternate" type="text/markdown" href="...">` goes.
fn alternate(html: &str) -> Option<String> {
  html.split("<link").skip(1).find_map(|rest| {
    let (tag, _) = rest.split_once('>')?;
    let value = |name: &str| {
      let after = tag.split_once(name)?.1.trim_start().strip_prefix('=')?.trim_start();
      match after.chars().next()? {
        quote @ ('"' | '\'') => after.split(quote).nth(1),
        _ => after.split_ascii_whitespace().next(),
      }
    };
    let is_markdown = value("type")?.eq_ignore_ascii_case("text/markdown");
    let is_alternate = value("rel")?
      .split_ascii_whitespace()
      .any(|rel| rel.eq_ignore_ascii_case("alternate"));
    let href = value("href")?.replace("&amp;", "&");
    (is_markdown && is_alternate).then_some(href)
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_page_names_its_markdown() {
    let html = r#"<link rel=stylesheet href=/a.css><link rel="alternate" type="application/rss+xml" href="/feed">
      <link type='text/markdown' rel='alternate' href='/page.md?a=1&amp;b=2'>"#;
    assert_eq!(alternate(html).as_deref(), Some("/page.md?a=1&b=2"));
    assert_eq!(alternate("<p>none</p><link"), None);
  }

  #[test]
  fn a_host_says_when_to_come_again_in_seconds_or_by_date() {
    assert_eq!(retry_after("7"), Some(Duration::from_secs(7)));
    let soon = httpdate::fmt_http_date(std::time::SystemTime::now() + Duration::from_secs(60));
    assert!(retry_after(&soon).is_some_and(|wait| wait > Duration::from_secs(50)));
    assert_eq!(retry_after("whenever"), None);
  }
}
