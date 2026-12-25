//! Requests of the scenario's own. They have the cookies of the browser, so an
//! API can be asked as the person who is signed in.

use ferridriver::http_client::{HttpClient, HttpResponse, RequestOptions};
use ferridriver_bdd_macros::{then, when};

use super::json;
use crate::step::StepError;
use crate::world::BrowserWorld;

/// What the last request was answered with.
struct Answer(HttpResponse);

fn answer(world: &BrowserWorld) -> Result<&HttpResponse, StepError> {
  let answer = world.get_state::<Answer>().map(|answer| &answer.0);
  answer.ok_or_else(|| StepError::from("nothing has been asked yet: send a request first"))
}

async fn send(world: &mut BrowserWorld, method: &str, url: &str, options: RequestOptions) -> Result<(), StepError> {
  let client: HttpClient = match world.context() {
    Ok(context) => context.request(),
    // A scenario without a browser asks as nobody.
    Err(_) => world.request().clone(),
  };
  let options = RequestOptions {
    method: Some(method.to_ascii_uppercase()),
    ..options
  };
  let answer = client.fetch(&super::resolve_url(url)).options(options).await;
  let answer = answer.map_err(|e| StepError::wrap(format!("{method} {url}"), &e))?;
  world.set_state(Answer(answer));
  Ok(())
}

#[when("I send a {word} request to {string}", browser = false)]
async fn send_request(world: &mut BrowserWorld, method: String, url: String) {
  send(world, &method, &url, RequestOptions::default()).await?;
}

/// JSON is sent as such, anything else as text.
#[when("I send a {word} request to {string} with:", browser = false)]
async fn send_request_with(world: &mut BrowserWorld, method: String, url: String, docstring: Option<&str>) {
  let body = docstring.ok_or_else(|| StepError::from("the body has to follow the step"))?;
  let json_data = serde_json::from_str(body).ok();
  let options = RequestOptions {
    text_data: json_data.is_none().then(|| body.to_string()),
    json_data,
    ..RequestOptions::default()
  };
  send(world, &method, &url, options).await?;
}

#[when("I send a {word} request to {string} with the form:", browser = false)]
async fn send_form(world: &mut BrowserWorld, method: String, url: String, table: Option<&DataTable>) {
  let options = RequestOptions {
    form: Some(super::pairs(table)?),
    ..RequestOptions::default()
  };
  send(world, &method, &url, options).await?;
}

#[then("the response status should be {int}", browser = false)]
async fn status_should_be(world: &mut BrowserWorld, expected: u32) {
  let actual = u32::from(answer(world)?.status());
  if actual != expected {
    let message = format!("the response status is {actual}, not {expected}");
    return Err(StepError::mismatch(message, expected.to_string(), actual.to_string()));
  }
}

#[then("the response should contain {string}", browser = false)]
async fn should_contain(world: &mut BrowserWorld, part: String) {
  let body = answer(world)?.text()?;
  if !body.contains(&part) {
    return Err(StepError::mismatch(
      format!("the response does not contain \"{part}\""),
      part,
      body,
    ));
  }
}

/// It may have more than this in it.
#[then("the response should have:", browser = false)]
async fn should_have(world: &mut BrowserWorld, docstring: Option<&str>) {
  let expected = json::parse(docstring)?;
  let actual = answer(world)?.json_value()?;
  if let Some(missing) = json::missing(&actual, &expected) {
    let pretty = |value: &serde_json::Value| serde_json::to_string_pretty(value).unwrap_or_default();
    return Err(StepError::mismatch(missing, pretty(&expected), pretty(&actual)));
  }
}

#[then("the response field {string} should be {string}", browser = false)]
async fn field_should_be(world: &mut BrowserWorld, path: String, expected: String) {
  let body = answer(world)?.json_value()?;
  let actual = match json::field(&body, &path) {
    Some(serde_json::Value::String(text)) => text.clone(),
    Some(value) => value.to_string(),
    None => return Err(StepError::from(format!("the response has no field {path}"))),
  };
  if actual != expected {
    let message = format!("{path} is \"{actual}\", not \"{expected}\"");
    return Err(StepError::mismatch(message, expected, actual));
  }
}

#[then("the response header {string} should contain {string}", browser = false)]
async fn header_should_contain(world: &mut BrowserWorld, name: String, part: String) {
  let value = answer(world)?.header(&name).unwrap_or_default();
  if !value.contains(&part) {
    let message = format!("the response header {name} is \"{value}\", without \"{part}\"");
    return Err(StepError::mismatch(message, part, value));
  }
}
