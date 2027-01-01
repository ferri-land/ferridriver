//! `ferridriver fetch` — what pages say, without a script.
//!
//! One browser is kept warm for all of them. Its pages are used again, since opening one
//! costs more than most pages take to load, and a browser that is only read for text
//! never asks for images, media, fonts or trackers.

mod hosts;
mod robots;
mod session;
mod sink;
mod visit;

use std::io::Read as _;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Context as _;
use ferridriver::Family;
use ferridriver::Page;
use ferridriver::content::ExtractSpec;
use ferridriver::context::BrowserContext;
use ferridriver::http_client::{HttpClient, HttpClientOptions};
use ferridriver::options::{BrowserContextOptions, StorageStateInput, ViewportOption};
use ferridriver_config::FerridriverConfig;
use ferridriver_mcp::McpServerConfig;
use futures::StreamExt as _;
use futures::stream::FuturesUnordered;
use reqwest::Url;
use tokio::sync::Semaphore;

use crate::cli::{FetchArgs, Output};
use crate::commands::instance;
use crate::ui;
use hosts::{Hosts, Turn};
use sink::{Answer, Failure, Sink};
use visit::{Again, Plan};

/// Pages a tab reads before a new one takes its place, so that none grows without end.
const PAGES_A_TAB: usize = 100;

/// Hosts that only count visitors, in the way of a browser's resolver rules.
const TRACKERS: &[&str] = &[
  "*.google-analytics.com",
  "*.googletagmanager.com",
  "*.doubleclick.net",
  "*.googlesyndication.com",
  "*.googleadservices.com",
  "connect.facebook.net",
  "*.hotjar.com",
  "*.segment.io",
  "*.segment.com",
  "*.mixpanel.com",
  "*.amplitude.com",
  "*.fullstory.com",
  "*.clarity.ms",
  "*.scorecardresearch.com",
  "*.quantserve.com",
  "*.criteo.com",
  "*.criteo.net",
  "*.taboola.com",
  "*.outbrain.com",
  "*.adnxs.com",
  "*.amazon-adsystem.com",
  "*.newrelic.com",
  "*.nr-data.net",
  "bat.bing.com",
  "*.chartbeat.com",
  "*.chartbeat.net",
  "*.parsely.com",
];

pub(crate) async fn run(mut config: FerridriverConfig, args: FetchArgs) -> anyhow::Result<()> {
  let mut urls = targets(&args)?;
  let extract = args.extract.as_deref().map(read_spec).transpose()?;
  let mut plan = Plan::of(&args, extract);
  // A spec alone asks for its data and nothing beside it.
  if plan.extract.is_some() && plan.outputs == [Output::Markdown] {
    plan.outputs.clear();
  }
  let sink = sink_for(&args, &plan, &mut urls)?;
  if urls.is_empty() {
    ui::note("nothing left to read");
    return Ok(());
  }

  let source = match &args.session {
    Some(id) => Source::Session(id.clone()),
    None => Box::pin(Source::open(&mut config, &args, &plan)).await?,
  };
  let client = match &source {
    Source::Own { context, .. } => context.request(),
    Source::Session(_) => HttpClient::new(HttpClientOptions::default()),
  };
  let fetcher = Fetcher {
    hosts: Hosts::new(
      client.clone(),
      args.per_host,
      Duration::from_millis(args.delay),
      args.ignore_robots,
    ),
    at_once: Semaphore::new(args.concurrency.unwrap_or_else(usual_concurrency).max(1)),
    retries: args.retries,
    client,
    source,
    plan,
    tabs: Mutex::default(),
  };
  let count = urls.len();
  let outcome = tokio::select! {
    outcome = read_all(&fetcher, urls, &sink) => outcome,
    _ = tokio::signal::ctrl_c() => Err(anyhow::anyhow!("interrupted")),
  };
  let closed = fetcher.source.close().await;
  let failed = outcome?;
  closed?;
  if failed > 0 {
    if count > 1 {
      ui::stderrln!("{}", ui::failure(&format!("{failed} of {count} pages failed")));
    }
    return Err(crate::error::AlreadyReported(ferridriver_test::exit::FAILED).into());
  }
  Ok(())
}

/// Pages load on many threads of the browser and little of this process.
fn usual_concurrency() -> usize {
  std::thread::available_parallelism().map_or(4, |cores| cores.get().clamp(2, 8))
}

async fn read_all(fetcher: &Fetcher, urls: Vec<Url>, sink: &Sink) -> anyhow::Result<usize> {
  let mut reading: FuturesUnordered<_> = urls.iter().map(|url| fetcher.fetch(url)).collect();
  let mut failed = 0;
  while let Some(answer) = reading.next().await {
    if let Some(failure) = &answer.error {
      failed += 1;
      ui::stderrln!("{} {}: {}", ui::glyph_fail(), answer.url, failure.message);
    }
    sink.write(&answer)?;
  }
  Ok(failed)
}

struct Fetcher {
  hosts: Hosts,
  at_once: Semaphore,
  retries: u32,
  client: HttpClient,
  source: Source,
  plan: Plan,
  /// Pages that wait for their next address, and how many they have had.
  tabs: Mutex<Vec<(Page, usize)>>,
}

impl Fetcher {
  async fn fetch(&self, url: &Url) -> Answer {
    let mut tries = 0;
    loop {
      // A page that waits for its host does not keep one of another waiting.
      let Ok(mut turn) = self.hosts.turn(url).await else {
        return failed(
          url,
          "robots",
          "the site's robots.txt asks not to (--ignore-robots reads it all the same)",
        );
      };
      let Ok(slot) = self.at_once.acquire().await else {
        return failed(url, "browser", "the run is over");
      };
      if self.plan.prefer_markdown {
        turn.begin();
        if let Some(answer) = visit::offered_markdown(&self.client, url, self.plan.timeout).await {
          return answer;
        }
      }
      let failure = match self.visit(url, &mut turn).await {
        Ok(answer) => return answer,
        Err(failed) => failed,
      };
      let wait = match failure.again {
        _ if tries >= self.retries => None,
        Again::Never => None,
        Again::Soon => Some(Duration::from_millis(500 << tries.min(5))),
        Again::After(wait) => Some(wait),
      };
      let Some(wait) = wait else {
        return failed(url, failure.failure.kind, failure.failure.message);
      };
      tries += 1;
      tracing::info!(url = %url, message = %failure.failure.message, ?wait, "reading it again");
      drop((slot, turn));
      if matches!(failure.again, Again::After(_)) {
        // It said so for every page it has.
        self.hosts.hold(url, wait).await;
      } else {
        tokio::time::sleep(wait).await;
      }
    }
  }

  async fn visit(&self, url: &Url, turn: &mut Turn) -> Result<Answer, visit::Failed> {
    let context = match &self.source {
      Source::Own { context, .. } => context,
      Source::Session(id) => {
        turn.begin();
        return Box::pin(session::visit(id, url, &self.plan)).await;
      },
    };
    let waiting = self.tabs.lock().unwrap_or_else(PoisonError::into_inner).pop();
    let (page, used) = match waiting {
      Some(tab) => tab,
      None => (context.new_page().await?, 0),
    };
    turn.begin();
    // The time a page may take holds for all of it, whatever its browser still does.
    let visit = tokio::time::timeout(
      self.plan.timeout + Duration::from_secs(5),
      visit::visit(&page, url, &self.plan),
    );
    let answer = visit.await.unwrap_or_else(|_| {
      Err(visit::Failed {
        failure: Failure {
          kind: "timeout",
          message: format!("Timeout {}ms exceeded.", self.plan.timeout.as_millis()),
        },
        again: Again::Soon,
      })
    });
    if answer.is_ok() && used + 1 < PAGES_A_TAB {
      self
        .tabs
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((page, used + 1));
    } else if let Err(error) = page.close().await {
      tracing::debug!(%error, "a page did not close");
    }
    answer
  }
}

fn failed(url: &Url, kind: &'static str, message: impl Into<String>) -> Answer {
  Answer {
    url: url.to_string(),
    final_url: None,
    status: None,
    title: String::new(),
    error: Some(Failure {
      kind,
      message: message.into(),
    }),
    ms: 0,
    contents: Vec::new(),
  }
}

/// The browser that reads, and what of it to close in the end.
enum Source {
  /// One this process holds, launched or connected to.
  Own {
    browser: Arc<ferridriver::Browser>,
    context: BrowserContext,
    launched: bool,
    own_context: bool,
  },
  /// One that a session's host holds.
  Session(String),
}

impl Source {
  async fn open(config: &mut FerridriverConfig, args: &FetchArgs, plan: &Plan) -> anyhow::Result<Self> {
    let mut mcp = std::mem::take(&mut *config.mcp);
    args.size.apply(&mut mcp.browser);
    let base = configured_options(&mcp);
    let spares = !args.load_all && !plan.draws();
    if let Some(name) = args.instance.as_deref() {
      let headed = args.browser.headless_override() == Some(false);
      let opened = Box::pin(instance::provision_instance(mcp, name, headed, false, None)).await?;
      let own_context = args.asks_for_context();
      let context = if own_context {
        opened
          .browser
          .new_context()
          .options(context_options(args, base.clone())?)
          .await?
      } else {
        (*opened.context).clone()
      };
      refuse_by_route(&context, spares).await?;
      return Ok(Self::Own {
        browser: opened.browser,
        context,
        launched: opened.launched || opened.created_session,
        own_context,
      });
    }
    let effective = args.browser.settle(&mut mcp)?;
    let headless = args.browser.headless_override().unwrap_or(true);
    let mode = args.browser.connect_mode();
    let launched = matches!(mode, ferridriver::state::ConnectMode::Launch);
    // Told at launch, Chromium never starts the requests, at no cost to those it does.
    let by_launch = launched && effective.browser.description().family == Family::Chromium;
    if by_launch && spares {
      let rules: Vec<String> = TRACKERS.iter().map(|host| format!("MAP {host} ~NOTFOUND")).collect();
      mcp.browser.args.extend([
        "--blink-settings=imagesEnabled=false".to_owned(),
        "--disable-remote-fonts".to_owned(),
        format!("--host-resolver-rules={}", rules.join(",")),
      ]);
    }
    if by_launch {
      ferridriver::options::append_chromium_spki_flag(&mut mcp.browser.args, &ca_certs(args)?)?;
    }
    let browser = Box::pin(instance::open_browser(mcp, mode, headless))
      .await
      .with_context(|| format!("starting {}", effective.browser.name()))?;
    let own_context = launched || args.asks_for_context();
    let opened = async {
      let context = if own_context {
        browser
          .new_context()
          .options(context_options(args, base.clone())?)
          .await?
      } else {
        browser.default_context()
      };
      refuse_by_route(&context, spares && !by_launch).await?;
      anyhow::Ok(context)
    };
    match opened.await {
      Ok(context) => Ok(Self::Own {
        browser: Arc::new(browser),
        context,
        launched,
        own_context,
      }),
      Err(error) => {
        if launched {
          let _ = browser.close().await;
        }
        Err(error)
      },
    }
  }

  /// Leave a browser that was running as it was.
  async fn close(&self) -> anyhow::Result<()> {
    if let Self::Own {
      browser,
      context,
      launched,
      own_context,
    } = self
    {
      if *launched {
        browser.close().await?;
      } else if *own_context {
        context.close().await?;
      }
    }
    Ok(())
  }
}

/// Refuse what text is read without, one request at a time.
async fn refuse_by_route(context: &BrowserContext, refuses: bool) -> anyhow::Result<()> {
  if refuses {
    context
      .route("**/*", |route: ferridriver::route::Route| async move {
        let unread = matches!(route.request().resource_type(), "image" | "media" | "font");
        let _ = if unread {
          route.abort().await
        } else {
          route.fallback().await
        };
      })
      .await?;
  }
  Ok(())
}

impl FetchArgs {
  fn asks_for_context(&self) -> bool {
    self.storage_state.is_some()
      || self.proxy.is_some()
      || self.user_agent.is_some()
      || self.no_js
      || !self.headers.is_empty()
      || !self.ca_certs.is_empty()
  }
}

/// What the config says of every page: its size, or the device it is on.
fn configured_options(mcp: &ferridriver_config::mcp::McpConfig) -> BrowserContextOptions {
  let mut options = McpServerConfig::default_context_options(mcp).unwrap_or_default();
  if let (ViewportOption::Default, Some(size)) = (&options.viewport, McpServerConfig::default_viewport(mcp)) {
    options.viewport = ViewportOption::Size {
      width: size.width,
      height: size.height,
    };
  }
  options
}

fn context_options(args: &FetchArgs, base: BrowserContextOptions) -> anyhow::Result<BrowserContextOptions> {
  let mut headers = rustc_hash::FxHashMap::default();
  for header in &args.headers {
    let (name, value) = header
      .split_once(':')
      .ok_or_else(|| crate::error::usage(format!("--header {header:?} is not `Name: value`")))?;
    headers.insert(name.trim().to_owned(), value.trim().to_owned());
  }
  Ok(BrowserContextOptions {
    user_agent: args.user_agent.clone().or(base.user_agent),
    java_script_enabled: args.no_js.then_some(false),
    extra_http_headers: (!headers.is_empty()).then_some(headers),
    ca_certs: ca_certs(args)?,
    storage_state: args.storage_state.clone().map(StorageStateInput::Path),
    proxy: args
      .proxy
      .as_deref()
      .map(|url| super::browser::proxy_from_url(url, None))
      .transpose()?,
    // Reading a page is no reason to save what it offers for download.
    accept_downloads: Some(false),
    ..base
  })
}

fn ca_certs(args: &FetchArgs) -> anyhow::Result<Vec<String>> {
  let read = |path: &std::path::PathBuf| {
    std::fs::read_to_string(path).with_context(|| format!("reading --ca-cert {}", path.display()))
  };
  args.ca_certs.iter().map(read).collect()
}

fn read_spec(spec: &str) -> anyhow::Result<ExtractSpec> {
  let text = match spec.strip_prefix('@') {
    Some(path) => std::fs::read_to_string(path).with_context(|| format!("reading --extract {path}"))?,
    None => spec.to_owned(),
  };
  let spec: serde_json::Value =
    serde_json::from_str(&text).map_err(|error| crate::error::usage(format!("--extract is not JSON: {error}")))?;
  Ok(ExtractSpec::from(spec))
}

/// Everything to read, each address once.
fn targets(args: &FetchArgs) -> anyhow::Result<Vec<Url>> {
  let mut written = args.urls.clone();
  if let Some(path) = &args.urls_file {
    let text = if path == Path::new("-") {
      let mut text = String::new();
      std::io::stdin()
        .read_to_string(&mut text)
        .context("reading standard input")?;
      text
    } else {
      std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?
    };
    let lines = text
      .lines()
      .map(str::trim)
      .filter(|line| !line.is_empty() && !line.starts_with('#'));
    written.extend(lines.map(str::to_owned));
  }
  if written.is_empty() {
    return Err(crate::error::usage(
      "name a page to read, or a file of them with --urls-file",
    ));
  }
  let mut seen = rustc_hash::FxHashSet::default();
  let mut urls = Vec::with_capacity(written.len());
  for url in &written {
    let url = address(url).ok_or_else(|| crate::error::usage(format!("{url:?} is not an address")))?;
    if seen.insert(url.clone()) {
      urls.push(url);
    }
  }
  Ok(urls)
}

/// The address someone means by `example.com`, `localhost:3000` or `page.html`.
fn address(written: &str) -> Option<Url> {
  if let Ok(url) = Url::parse(written)
    && (written.contains("://") || matches!(url.scheme(), "data" | "about"))
  {
    return Some(url);
  }
  let path = Path::new(written);
  if path.is_file() {
    return Url::from_file_path(std::path::absolute(path).ok()?).ok();
  }
  let host = written.split(['/', ':', '?', '#']).next().unwrap_or_default();
  let here = matches!(host, "localhost" | "127.0.0.1" | "0.0.0.0")
    || written.starts_with("[::1]")
    || host.ends_with(".localhost");
  let scheme = if here { "http" } else { "https" };
  let url = Url::parse(&format!("{scheme}://{written}")).ok()?;
  (here
    || url
      .host_str()
      .is_some_and(|host| host.contains('.') || host.contains(':')))
  .then_some(url)
}

/// Where the answers go, `urls` left without the pages a file to go on with has.
fn sink_for(args: &FetchArgs, plan: &Plan, urls: &mut Vec<Url>) -> anyhow::Result<Sink> {
  if let Some(path) = &args.resume {
    let (sink, done) = Sink::resumed(path)?;
    urls.retain(|url| !done.contains(url.as_str()));
    return Ok(sink);
  }
  let single = urls.len() == 1 && plan.outputs.len() + usize::from(plan.extract.is_some()) == 1;
  match &args.output {
    Some(path) if !single || path.is_dir() || path.as_os_str().to_string_lossy().ends_with('/') => {
      Sink::directory(path.clone())
    },
    Some(path) => Ok(Sink::Plain { to: Some(path.clone()) }),
    None if single && !ui::json() => Ok(Sink::Plain { to: None }),
    None => Ok(Sink::Lines),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn an_address_is_what_someone_means_by_it() {
    let read = |written| address(written).map(|url| url.to_string());
    assert_eq!(read("example.com/a").as_deref(), Some("https://example.com/a"));
    assert_eq!(read("localhost:3000").as_deref(), Some("http://localhost:3000/"));
    assert_eq!(read("127.0.0.1:8080/x").as_deref(), Some("http://127.0.0.1:8080/x"));
    assert_eq!(read("http://example.com").as_deref(), Some("http://example.com/"));
    assert_eq!(read("data:text/html,<p>").as_deref(), Some("data:text/html,<p>"));
    assert_eq!(read("nonsense"), None);
  }
}
