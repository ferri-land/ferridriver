use std::sync::Arc;

use ferridriver_webdriver_proto::capabilities::{RequestedCapabilities, SessionCapabilities};
use ferridriver_webdriver_proto::document::{Arguments, ExecuteSync};

use super::browser::WebDriverBrowser;
use super::session::{CreatedSession, Target, WebDriverSession};
use crate::backend::AnyBrowser;
use crate::backend::WebDriverProtocol;
use crate::error::{FerriError, Result};

#[cfg(test)]
#[path = "android_tests.rs"]
mod tests;

pub(crate) async fn connect_android_chrome(
  endpoint: &str,
  asked: RequestedCapabilities,
  headers: Option<&rustc_hash::FxHashMap<String, String>>,
  timeout_ms: Option<u64>,
  protocol: WebDriverProtocol,
) -> Result<AnyBrowser> {
  let timeout_ms = timeout_ms.unwrap_or(30_000);
  let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
  let asked = asked.or(RequestedCapabilities {
    browser_name: Some("Chrome".into()),
    ..Default::default()
  });
  let created = Box::pin(WebDriverSession::create(
    super::http_client(headers)?,
    super::session_url(endpoint)?,
    asked.into(),
    timeout_ms,
    headers,
  ))
  .await?;
  let owner = Arc::clone(&created.session);
  let attach = attach(created, endpoint, headers, deadline, timeout_ms, protocol);
  let result = if timeout_ms == 0 {
    attach.await
  } else {
    tokio::time::timeout_at(deadline, attach)
      .await
      .unwrap_or_else(|_| Err(FerriError::timeout("attaching to Appium Chrome", timeout_ms)))
  };
  match result {
    Ok(browser) => Ok(browser),
    Err(error) => {
      if let Err(cleanup) = owner.close().await {
        return Err(FerriError::backend(format!("{error}; cleanup failed: {cleanup}")));
      }
      Err(error)
    },
  }
}

async fn attach(
  mut created: CreatedSession,
  endpoint: &str,
  headers: Option<&rustc_hash::FxHashMap<String, String>>,
  deadline: tokio::time::Instant,
  timeout_ms: u64,
  protocol: WebDriverProtocol,
) -> Result<AnyBrowser> {
  let versioned =
    |capabilities: &SessionCapabilities| capabilities.browser_version.as_ref().is_some_and(|v| !v.is_empty());
  if protocol == WebDriverProtocol::Classic && versioned(&created.capabilities) {
    return WebDriverBrowser::from_created(created, deadline, timeout_ms)
      .await
      .map(AnyBrowser::WebDriver);
  }
  let capabilities = created
    .session
    .execute(
      Target::default(),
      &ExecuteSync {
        script: "mobile: getChromeCapabilities",
        args: &Arguments::default(),
      },
      timeout_ms,
    )
    .await;
  let capabilities: SessionCapabilities = match capabilities {
    Ok(told) => serde_json::from_value(told)
      .map_err(|error| FerriError::protocol("Appium Chrome capabilities", error.to_string()))?,
    Err(FerriError::Unsupported(_)) => {
      return WebDriverBrowser::from_created(created, deadline, timeout_ms)
        .await
        .map(AnyBrowser::WebDriver);
    },
    Err(error) => return Err(error),
  };
  if !versioned(&created.capabilities) && versioned(&capabilities) {
    Arc::make_mut(&mut created.capabilities)
      .browser_version
      .clone_from(&capabilities.browser_version);
  }
  if protocol == WebDriverProtocol::Classic {
    return WebDriverBrowser::from_created(created, deadline, timeout_ms)
      .await
      .map(AnyBrowser::WebDriver);
  }
  let discovery = discovery_url(&capabilities)?;
  let remote_loopback = discovery.as_ref().is_some_and(|discovery| {
    discovery.host_str().is_some_and(is_loopback)
      && reqwest::Url::parse(endpoint).is_ok_and(|url| !url.host_str().is_some_and(is_loopback))
  });
  let Some(discovery) = discovery.filter(|_| !remote_loopback) else {
    return WebDriverBrowser::from_created(created, deadline, timeout_ms)
      .await
      .map(AnyBrowser::WebDriver);
  };
  let payload = super::http_client(None)?
    .get(discovery)
    .send()
    .await
    .map_err(|error| FerriError::backend(format!("Chrome discovery failed: {}", error.without_url())))?
    .error_for_status()
    .map_err(|error| FerriError::backend(format!("Chrome discovery failed: {}", error.without_url())))?
    .json::<Version>()
    .await
    .map_err(|error| FerriError::protocol("Chrome discovery", error.without_url().to_string()))?;
  let socket = payload
    .web_socket_debugger_url
    .as_deref()
    .ok_or_else(|| FerriError::protocol("Chrome discovery", "response omitted webSocketDebuggerUrl"))?;
  let socket_headers = headers
    .filter(|_| super::same_origin(endpoint, socket))
    .map_or_default(|headers| {
      headers
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
    });
  let browser = Box::pin(crate::backend::cdp::CdpBrowser::connect_owned_webdriver(
    socket,
    &socket_headers,
    created.session,
  ))
  .await?;
  Ok(AnyBrowser::Cdp(browser))
}

/// What Chrome answers at `/json/version`.
#[derive(serde::Deserialize)]
struct Version {
  #[serde(rename = "webSocketDebuggerUrl")]
  web_socket_debugger_url: Option<String>,
}

fn discovery_url(capabilities: &SessionCapabilities) -> Result<Option<reqwest::Url>> {
  let options = capabilities.chrome_options.as_ref();
  let Some(address) = options.and_then(|options| options.debugger_address.as_deref()) else {
    return Ok(None);
  };
  if address.is_empty() {
    return Err(FerriError::protocol(
      "Appium Chrome capabilities",
      "debuggerAddress must be a non-empty address",
    ));
  }
  let mut url = reqwest::Url::parse(&format!("http://{address}"))
    .map_err(|_| FerriError::protocol("Appium Chrome capabilities", "invalid debuggerAddress"))?;
  if url.host_str().is_none()
    || !url.username().is_empty()
    || url.password().is_some()
    || url.path() != "/"
    || url.query().is_some()
    || url.fragment().is_some()
  {
    return Err(FerriError::protocol(
      "Appium Chrome capabilities",
      "invalid debuggerAddress",
    ));
  }
  url.set_path("/json/version");
  Ok(Some(url))
}

fn is_loopback(host: &str) -> bool {
  host.eq_ignore_ascii_case("localhost")
    || host
      .trim_matches(['[', ']'])
      .parse::<std::net::IpAddr>()
      .is_ok_and(|ip| ip.is_loopback())
}
