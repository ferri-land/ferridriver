//! What a site keeps in the browser: cookies and storage.

use ferridriver::backend::CookieData;
use ferridriver::protocol::SerializedArgument;
use ferridriver_bdd_macros::{given, step, then};
use ferridriver_test::expect::expect_poll;

use crate::step::StepError;
use crate::world::BrowserWorld;

/// For the site the page is on, or the one the run is about.
#[given("the cookie {string} is {string}")]
async fn set_cookie(world: &mut BrowserWorld, name: String, value: String) {
  let page = world.page()?.url();
  let url = if page.starts_with("http") {
    page
  } else {
    super::resolve_url("/")
  };
  let cookie = CookieData {
    name,
    value,
    url: Some(url),
    domain: String::new(),
    path: String::new(),
    secure: false,
    http_only: false,
    expires: None,
    same_site: None,
    partition_key: None,
  };
  let set = world.context()?.add_cookies([cookie]).await;
  set.map_err(|e| StepError::wrap("set the cookie", &e))?;
}

#[step("I clear my cookies")]
async fn clear_cookies(world: &mut BrowserWorld) {
  let clear = world.context()?.clear_cookies().await;
  clear.map_err(|e| StepError::wrap("clear the cookies", &e))?;
}

/// The value of a cookie as it becomes what `expected` wants, `None` for none.
async fn cookie_becomes(world: &BrowserWorld, name: String, expected: Option<String>) -> Result<(), StepError> {
  let context = world.context()?.clone();
  let value = expect_poll(move || {
    let (context, name) = (context.clone(), name.clone());
    async move {
      let cookies = context.cookies().await.unwrap_or_default();
      cookies
        .into_iter()
        .find(|cookie| cookie.name == name)
        .map(|cookie| cookie.value)
    }
  });
  value.to_equal(expected).await.map_err(StepError::from)
}

#[then("the cookie {string} should be {string}")]
async fn cookie_should_be(world: &mut BrowserWorld, name: String, value: String) {
  cookie_becomes(world, name, Some(value)).await?;
}

#[then("there should be no cookie {string}")]
async fn no_cookie(world: &mut BrowserWorld, name: String) {
  cookie_becomes(world, name, None).await?;
}

fn arguments(values: &[&str]) -> Result<SerializedArgument, StepError> {
  let arguments = ferridriver::protocol::argument_from_serde(values);
  arguments.map_err(|e| StepError::wrap("pass the values to the page", &e))
}

/// In `localStorage`, of the site the page is on.
#[given("the stored value {string} is {string}")]
async fn store(world: &mut BrowserWorld, key: String, value: String) {
  let set = "([key, value]) => localStorage.setItem(key, value)";
  let set = world
    .page()?
    .evaluate_serialized(set, arguments(&[&key, &value])?, Some(true));
  set.await.map_err(|e| StepError::wrap(format!("store \"{key}\""), &e))?;
}

#[then("the stored value {string} should be {string}")]
async fn stored_should_be(world: &mut BrowserWorld, key: String, value: String) {
  let page = world.page()?.clone();
  let key = arguments(&[&key])?;
  let stored = expect_poll(move || {
    let (page, key) = (page.clone(), key.clone());
    async move {
      let get = "([key]) => localStorage.getItem(key)";
      let value = page.evaluate_serialized(get, key, Some(true)).await.ok()?;
      value.as_str().map(str::to_string)
    }
  });
  stored.to_equal(Some(value)).await?;
}

/// Cookies and storage, for a later scenario to start from, such as one that
/// is signed in.
#[step("I save the session as {string}")]
async fn save_session(world: &mut BrowserWorld, file: String) {
  let path = world.resolve_output_path(&file);
  let state = world.context()?.storage_state().path(&path).await;
  state.map_err(|e| StepError::wrap(format!("save the session as \"{file}\""), &e))?;
}

/// One that was saved, or that is kept with the feature.
#[given("I have the session {string}")]
async fn have_session(world: &mut BrowserWorld, file: String) {
  let path = world.resolve_io_path(&file);
  let read = std::fs::read_to_string(&path).map_err(|e| StepError::from(format!("read {}: {e}", path.display())))?;
  let state = serde_json::from_str::<serde_json::Value>(&read)
    .map_err(|e| StepError::from(format!("{file} is no session: {e}")))?;
  let set = world.page()?.set_storage_state(state).await;
  set.map_err(|e| StepError::wrap(format!("take up the session \"{file}\""), &e))?;
}
