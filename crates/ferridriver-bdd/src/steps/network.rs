//! What the page asks of its servers, and what it is given.

use std::path::Path;

use ferridriver::network::Request;
use ferridriver::url_matcher::UrlMatcher;
use ferridriver_bdd_macros::{given, step, then};
use ferridriver_test::expect::expect_poll;

use super::json;
use crate::step::StepError;
use crate::world::BrowserWorld;

/// The requests `url` stands for: a glob, or else the end of an address, with
/// any query.
fn requests_to(url: &str) -> Result<UrlMatcher, StepError> {
  let glob = if url.contains('*') {
    url.to_string()
  } else {
    format!("**{url}{{,\\?*,#*}}")
  };
  UrlMatcher::glob(&glob).map_err(|e| StepError::wrap(format!("\"{url}\" is no address"), &e))
}

/// The status a step names, such as 200.
fn status(status: i64) -> Result<u16, StepError> {
  let known = u16::try_from(status).ok().filter(|status| (100..600).contains(status));
  known.ok_or_else(|| StepError::from(format!("{status} is not an HTTP status")))
}

async fn answer(world: &BrowserWorld, url: &str, status: u16, kind: &str, body: Vec<u8>) -> Result<(), StepError> {
  let kind = kind.to_string();
  let route = world.page()?.route(requests_to(url)?, move |route| {
    route
      .fulfill()
      .status(status)
      .content_type(kind.as_str())
      .body(body.clone())
  });
  let route = route.await;
  route
    .map(|_| ())
    .map_err(|e| StepError::wrap(format!("answer requests to \"{url}\""), &e))
}

#[given("requests to {string} are answered with status {int}")]
async fn answer_with_status(world: &mut BrowserWorld, url: String, code: i64) {
  answer(world, &url, status(code)?, "text/plain", Vec::new()).await?;
}

#[given("requests to {string} are answered with:")]
async fn answer_with(world: &mut BrowserWorld, url: String, docstring: Option<&str>) {
  let (kind, body) = body_of(docstring)?;
  answer(world, &url, 200, kind, body).await?;
}

#[given("requests to {string} are answered with status {int} and:")]
async fn answer_with_status_and(world: &mut BrowserWorld, url: String, code: i64, docstring: Option<&str>) {
  let (kind, body) = body_of(docstring)?;
  answer(world, &url, status(code)?, kind, body).await?;
}

/// The path is from the directory of the feature.
#[given("requests to {string} are answered with the file {string}")]
async fn answer_with_file(world: &mut BrowserWorld, url: String, file: String) {
  let path = world.resolve_fixture_path(&file);
  let body = std::fs::read(&path).map_err(|e| StepError::from(format!("read {}: {e}", path.display())))?;
  answer(world, &url, 200, media_type(&path), body).await?;
}

fn body_of(docstring: Option<&str>) -> Result<(&'static str, Vec<u8>), StepError> {
  let body = docstring.ok_or_else(|| StepError::from("the answer has to follow the step"))?;
  let json = serde_json::from_str::<serde_json::Value>(body).is_ok();
  let kind = if json { "application/json" } else { "text/plain" };
  Ok((kind, body.as_bytes().to_vec()))
}

fn media_type(path: &Path) -> &'static str {
  match path.extension().and_then(|extension| extension.to_str()) {
    Some("json") => "application/json",
    Some("html" | "htm") => "text/html",
    Some("css") => "text/css",
    Some("js" | "mjs") => "text/javascript",
    Some("svg") => "image/svg+xml",
    Some("png") => "image/png",
    Some("jpg" | "jpeg") => "image/jpeg",
    Some("txt" | "csv") => "text/plain",
    Some("xml") => "application/xml",
    _ => "application/octet-stream",
  }
}

#[given("requests to {string} fail")]
async fn requests_fail(world: &mut BrowserWorld, url: String) {
  let route = world
    .page()?
    .route(requests_to(&url)?, ferridriver::prelude::Route::abort)
    .await;
  route.map_err(|e| StepError::wrap(format!("fail requests to \"{url}\""), &e))?;
}

#[step("I am offline")]
async fn offline(world: &mut BrowserWorld) {
  let offline = world.context()?.set_offline(true).await;
  offline.map_err(|e| StepError::wrap("go offline", &e))?;
}

#[step("I am back online")]
async fn online(world: &mut BrowserWorld) {
  let online = world.context()?.set_offline(false).await;
  online.map_err(|e| StepError::wrap("go online", &e))?;
}

/// The requests of the page so far that are of `method` and to `url`.
fn sent(world: &BrowserWorld, method: &str, url: &str) -> Result<impl Fn() -> Vec<Request> + use<>, StepError> {
  let page = world.page()?.clone();
  let to = requests_to(url)?;
  let method = method.to_ascii_uppercase();
  Ok(move || {
    let mut requests = page.requests();
    requests.retain(|request| request.method() == method && to.matches(request.url()));
    requests
  })
}

#[then("a {word} request to {string} should have been sent")]
async fn was_sent(world: &mut BrowserWorld, method: String, url: String) {
  let sent = sent(world, &method, &url)?;
  let some = expect_poll(move || std::future::ready(!sent().is_empty()));
  some.to_equal(true).await?;
}

#[then("no {word} request to {string} should have been sent")]
async fn was_not_sent(world: &mut BrowserWorld, method: String, url: String) {
  let sent = sent(world, &method, &url)?().len();
  if sent > 0 {
    return Err(StepError::from(format!(
      "{sent} {method} request(s) to \"{url}\" were sent"
    )));
  }
}

/// It may have had more than this in it.
#[then("a {word} request to {string} should have been sent with:")]
async fn was_sent_with(world: &mut BrowserWorld, method: String, url: String, docstring: Option<&str>) {
  let expected = json::parse(docstring)?;
  let sent = sent(world, &method, &url)?;
  let poll = expect_poll(move || {
    let bodies = sent()
      .into_iter()
      .map(|request| request.post_data_json().ok().flatten());
    let missing: Vec<String> = bodies
      .map(|body| match body {
        Some(body) => json::missing(&body, &expected).unwrap_or_default(),
        None => "it had no JSON".to_string(),
      })
      .collect();
    let found = missing.iter().any(String::is_empty);
    let told = if missing.is_empty() {
      "no such request was sent".to_string()
    } else {
      missing.join("\n")
    };
    std::future::ready(if found { String::new() } else { told })
  });
  poll.to_equal(String::new()).await?;
}

/// Headers of every request the page sends from now on.
#[given("requests are sent with these headers:")]
async fn extra_headers(world: &mut BrowserWorld, table: Option<&DataTable>) {
  let headers = super::pairs(table)?;
  let set = world.context()?.set_extra_http_headers(headers).await;
  set.map_err(|e| StepError::wrap("set the headers", &e))?;
}
