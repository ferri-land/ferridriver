//! `WebKit` `Network.requestIntercepted` route matching and execution.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use ferridriver_webkit_proto::network::{
  InterceptContinue, InterceptRequestWithError, InterceptRequestWithResponse, InterceptWithRequest, NetworkStage,
  RequestInterceptedEvent, ResourceErrorType,
};
use ferridriver_webkit_proto::runtime::{CallFunctionOn, RemoteObject};
use serde_json::Value;

use super::dispatch::Routes;
use super::network::string_headers;
use crate::backend::webkit::ConnectionError;
use crate::backend::webkit::connection::Session;
use crate::network::{Request, ResourceType};

/// Translate `Network.requestIntercepted` into a matched
/// [`crate::route::Route`] dispatch. When no route matches, continue
/// unmodified. `announced` is the request as it was told of just before.
pub(super) fn handle_request_intercepted(
  event: RequestInterceptedEvent,
  announced: Option<Request>,
  target: &Session,
  routes: &Routes,
  page: &crate::backend::PageBackref,
) {
  let target = target.clone();
  let routes = Arc::clone(routes);
  let page = page.clone();
  tokio::spawn(async move { dispatch_intercepted(target, routes, event, announced, page).await });
}

/// An interception that cannot be answered belongs to a page that has gone.
fn answered<T>(answer: Result<T, ConnectionError>) {
  if let Err(error) = answer {
    tracing::debug!(%error, "an intercepted request was not answered");
  }
}

async fn dispatch_intercepted(
  target: Session,
  routes: Routes,
  event: RequestInterceptedEvent,
  announced: Option<Request>,
  page: crate::backend::PageBackref,
) {
  let request_id = event.request_id.clone();
  let intercepted = intercepted(event, announced.as_ref().map_or_default(Request::kind));
  let has_match = {
    let guard = routes.read().await;
    crate::route::any_matching_route(&guard, &intercepted.url)
  };
  if !has_match {
    intercept_continue(&target, &request_id, crate::route::ContinueOverrides::default()).await;
    return;
  }
  let url = intercepted.url.clone();
  let action = crate::route::route_request(&routes, intercepted, announced).await;
  match action {
    crate::route::RouteAction::Continue(overrides) | crate::route::RouteAction::Fallback(overrides) => {
      intercept_continue(&target, &request_id, overrides).await;
    },
    // Chain-internal marker; never emitted as a terminal action. Fail
    // open like an unhandled route if it ever leaks.
    crate::route::RouteAction::PredicateRejected => {
      intercept_continue(&target, &request_id, crate::route::ContinueOverrides::default()).await;
    },
    crate::route::RouteAction::Fulfill(mut response) => {
      store_all_but_the_last_cookie(&page, &url, &mut response).await;
      intercept_fulfill(&target, &request_id, &response).await;
    },
    crate::route::RouteAction::Abort(reason) => {
      // Mirror Playwright's abort-reason → WebKit ResourceErrorType map
      // (`wkInterceptableRequest.ts:28-43`). `Cancellation` reads as a
      // benign user stop — an aborted NAVIGATION then resolves `goto`
      // instead of failing it — so only the reasons Playwright maps to
      // Cancellation get it; everything else (incl. the default
      // `failed`) is `General`.
      let error_type = match reason.to_lowercase().as_str() {
        "aborted" | "blockedbyclient" => ResourceErrorType::Cancellation,
        "accessdenied" => ResourceErrorType::AccessControl,
        "timedout" => ResourceErrorType::Timeout,
        _ => ResourceErrorType::General,
      };
      let error = InterceptRequestWithError {
        request_id: &request_id,
        error_type,
      };
      answered(target.send(&error).await);
    },
  }
}

fn intercepted(event: RequestInterceptedEvent, resource_type: ResourceType) -> crate::route::InterceptedRequest {
  // Base64 on the wire, as on `Network.requestWillBeSent`
  // (`wkInterceptableRequest.ts`).
  let post_data = event.request.post_data.and_then(|data| BASE64.decode(data).ok());
  crate::route::InterceptedRequest {
    request_id: event.request_id,
    url: event.request.url,
    method: event.request.method,
    headers: string_headers(&event.request.headers),
    post_data,
    resource_type,
  }
}

async fn intercept_continue(target: &Session, request_id: &str, overrides: crate::route::ContinueOverrides) {
  if overrides.url.is_none()
    && overrides.method.is_none()
    && overrides.headers.is_none()
    && overrides.post_data.is_none()
  {
    let unchanged = InterceptContinue {
      request_id,
      stage: NetworkStage::Request,
    };
    answered(target.send(&unchanged).await);
    return;
  }
  let post_data = overrides.post_data.map(|body| BASE64.encode(body));
  let changed = InterceptWithRequest {
    request_id,
    url: overrides.url.as_deref(),
    method: overrides.method.as_deref(),
    headers: overrides.headers.map(ferridriver_webkit_proto::Headers::from_iter),
    post_data: post_data.as_deref(),
  };
  answered(target.send(&changed).await);
}

pub(super) fn fulfilled_mime_type(response: &crate::route::FulfillResponse) -> String {
  let named = response.content_type.as_deref().or_else(|| {
    response
      .headers
      .iter()
      .rev()
      .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
      .map(|(_, value)| value.as_str())
  });
  let essence = named.map(|named| named.split_once(';').map_or(named, |(essence, _)| essence).trim());
  match essence {
    Some(essence) if !essence.is_empty() => essence.to_string(),
    _ => crate::route::sniff_content_type(&response.body).to_string(),
  }
}

/// The protocol has room for one value of each name, and the last would win. A list
/// means the same as several headers.
fn joined(headers: Vec<(String, String)>) -> Vec<(String, String)> {
  let mut out: Vec<(String, String)> = Vec::with_capacity(headers.len());
  for (name, value) in headers {
    let known = out.iter_mut().find(|(known, _)| known.eq_ignore_ascii_case(&name));
    match known {
      // One answer has one type and one length.
      Some((_, held)) if name.eq_ignore_ascii_case("content-type") || name.eq_ignore_ascii_case("content-length") => {
        *held = value;
      },
      Some((_, held)) => {
        held.push_str(", ");
        held.push_str(&value);
      },
      None => out.push((name, value)),
    }
  }
  out
}

/// The one header that is no list is `Set-Cookie`. So the browser is given the other
/// cookies before the answer, which has the last.
async fn store_all_but_the_last_cookie(
  page: &crate::backend::PageBackref,
  url: &str,
  response: &mut crate::route::FulfillResponse,
) {
  let is_cookie = |name: &str| name.eq_ignore_ascii_case("set-cookie");
  let Some(last) = response.headers.iter().rposition(|(name, _)| is_cookie(name)) else {
    return;
  };
  let mut others = Vec::new();
  let mut at = 0;
  response.headers.retain(|(name, value)| {
    let is_other = at != last && is_cookie(name);
    at += 1;
    if is_other {
      others.push(value.clone());
    }
    !is_other
  });
  if others.is_empty() {
    return;
  }
  let (Some(page), Ok(url)) = (page.upgrade(), reqwest::Url::parse(url)) else {
    return;
  };
  let others: Vec<&str> = others.iter().map(String::as_str).collect();
  for cookie in crate::http_client::cookie::parse_set_cookie_headers(&url, &others) {
    if let Err(error) = page.inner().set_cookie(cookie).await {
      tracing::warn!(%error, "a cookie of a made up answer was not stored");
    }
  }
}

async fn intercept_fulfill(target: &Session, request_id: &str, response: &crate::route::FulfillResponse) {
  // WebKit's interception never sniffs — the `mimeType` param decides how
  // the document is parsed. When the handler names no content type, run
  // the WHATWG sniffing step ourselves so fulfill renders the same as on
  // CDP/BiDi (where the browser sniffs the header-less response).
  let fulfilled = InterceptRequestWithResponse {
    request_id,
    content: &BASE64.encode(&response.body),
    base64_encoded: true,
    mime_type: &fulfilled_mime_type(response),
    status: response.status.into(),
    status_text: crate::route::status_text(response.status),
    headers: ferridriver_webkit_proto::Headers::from_iter(joined(response.effective_headers())),
  };
  answered(target.send(&fulfilled).await);
}

/// Translate a `Page.fileChooserOpened` event into a live
/// [`crate::file_chooser::FileChooser`] and dispatch through the
/// page's manager.
pub(super) fn dispatch_file_chooser(
  input: RemoteObject,
  target: &Session,
  page_backref: &crate::backend::PageBackref,
  manager: &crate::file_chooser::FileChooserManager,
) {
  let Some(object_id) = input.object_id else {
    return;
  };
  let Some(page) = page_backref.upgrade() else {
    return;
  };
  let target = target.clone();
  let manager = manager.clone();
  tokio::spawn(async move {
    // Inspect `element.multiple` lazily so the per-event dispatch
    // surfaces an accurate `isMultiple()`. PW `WebKit`'s
    // `fileChooserOpened` payload doesn't carry the field.
    let multiple = target
      .send(&CallFunctionOn {
        object_id: &object_id,
        function_declaration: "function(){return !!this.multiple}",
        arguments: None,
        do_not_pause_on_exceptions_and_mute_console: None,
        return_by_value: Some(true),
        generate_preview: None,
        emulate_user_gesture: None,
        await_promise: None,
      })
      .await;
    let is_multiple = multiple.is_ok_and(|answer| answer.result.value == Some(Value::Bool(true)));
    let element = crate::backend::webkit::element::WebKitElement::new(target, object_id);
    let any_element = crate::backend::AnyElement::WebKit(element);
    crate::backend::shared_page::dispatch_file_chooser_event(page, &manager, any_element, is_multiple).await;
  });
}

#[cfg(test)]
mod tests {
  use super::joined;

  #[test]
  fn repeated_headers_become_a_list() {
    let given = [
      ("vary", "Origin"),
      ("Content-Type", "text/plain"),
      ("Vary", "Accept"),
      ("content-type", "text/html"),
    ];
    let headers = joined(given.map(|(name, value)| (name.to_owned(), value.to_owned())).to_vec());
    let headers: Vec<_> = headers
      .iter()
      .map(|(name, value)| (name.as_str(), value.as_str()))
      .collect();
    assert_eq!(headers, [("vary", "Origin, Accept"), ("Content-Type", "text/html")]);
  }
}
