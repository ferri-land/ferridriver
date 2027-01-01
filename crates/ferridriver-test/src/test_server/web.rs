//! The app in a browser: the page, the socket that it talks over, and the trace viewer.

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{State, WebSocketUpgrade};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use ferridriver_viewer::{App, FileRoots};
use futures::future::BoxFuture;

use super::{Reception, TestServer};

/// UI mode in one page, built from `ui/`.
const APP: &str = include_str!("../ui_assets/app.html");

/// What the trace viewer looks like within it.
const VIEWER_STYLE: &str = include_str!("viewer.css");

/// UI mode that is on.
pub struct UiSession {
  pub server: TestServer,
  /// Done when the window is closed, which ends the session as it does in Playwright.
  pub closed: BoxFuture<'static, ()>,
}

/// Serve UI mode for the project in `root`, say where, and open a window on it unless a `port`
/// says that something else will connect.
///
/// # Errors
///
/// Errors if it cannot be served, or its address cannot be told.
pub async fn open(root: &Path, output_dir: &Path, port: Option<u16>) -> ferridriver::error::Result<UiSession> {
  use std::io::Write as _;

  let (server, url) = start(TestServerOptions {
    host: "127.0.0.1".to_string(),
    port,
    file_roots: vec![root.to_path_buf(), output_dir.to_path_buf()],
  })
  .await?;
  let mut out = std::io::stdout().lock();
  writeln!(out, "\n  ferridriver UI mode\n\n  {url}\n")?;
  out.flush()?;
  drop(out);
  let closed = Box::pin(async move {
    if port.is_none() {
      match ferridriver_viewer::open_app_window(&url).await {
        Ok(()) => return,
        Err(error) => eprintln!("could not open a window ({error}); open the URL above yourself"),
      }
    }
    // With no window to close, the session is there until it is interrupted.
    std::future::pending::<()>().await;
  });
  Ok(UiSession { server, closed })
}

/// How to bind the server.
struct TestServerOptions {
  host: String,
  port: Option<u16>,
  /// Directories the trace viewer may read trace files from — the output
  /// directory (live traces, finished zips) and the project root.
  file_roots: Vec<PathBuf>,
}

/// Bind the server and serve the UI app in the background.
///
/// # Errors
///
/// Errors if the listener cannot bind.
async fn start(options: TestServerOptions) -> ferridriver::error::Result<(TestServer, String)> {
  use ferridriver::FerriError;

  let (server, reception) = TestServer::new();
  // The websocket path is unguessable, exactly as in Playwright: the
  // page is told the path in its query string, and a drive-by page on
  // another origin cannot construct it.
  let ws_guid = guid();

  let ip: std::net::IpAddr = options
    .host
    .parse()
    .map_err(|e| FerriError::backend(format!("invalid host {}: {e}", options.host)))?;
  let listener = tokio::net::TcpListener::bind(SocketAddr::new(ip, options.port.unwrap_or(0)))
    .await
    .map_err(|e| FerriError::backend(format!("bind test server: {e}")))?;
  let addr = listener
    .local_addr()
    .map_err(|e| FerriError::backend(format!("test server local_addr: {e}")))?;

  let viewer = tokio::net::TcpListener::bind(SocketAddr::new(ip, 0))
    .await
    .map_err(|e| FerriError::backend(format!("bind the trace viewer: {e}")))?;
  let viewer_port = viewer
    .local_addr()
    .map_err(|e| FerriError::backend(format!("trace viewer local_addr: {e}")))?
    .port();

  let query = format!("/?ws={ws_guid}&viewer={viewer_port}");
  let url = format!("http://{}{query}", ferridriver_viewer::browsable(addr));
  let roots = FileRoots::new(options.file_roots);
  let app = Router::new()
    .route(
      "/",
      get(move |request: axum::extract::Request| std::future::ready(app_page(&query, &request))),
    )
    .route("/file", get(attached_file))
    .with_state(Arc::new(roots.clone()))
    .merge(
      Router::new()
        .route(&format!("/{ws_guid}"), get(upgrade))
        .with_state(reception),
    );
  let traces = ferridriver_viewer::router(App::TraceViewer, roots)
    .merge(Router::new().route(VIEWER_PAGE, get(|| std::future::ready(viewer_page()))));
  for (listener, app) in [(listener, app), (viewer, traces)] {
    tokio::spawn(async move {
      let _ = axum::serve(listener, ferridriver_viewer::dialled_by_address(app)).await;
    });
  }

  Ok((server, url))
}

/// The page of the trace viewer that is made to be in a frame.
const VIEWER_PAGE: &str = "/trace/uiModeTrace.html";

fn viewer_page() -> Response {
  let Some(page) = App::TraceViewer.asset("uiModeTrace.html") else {
    return StatusCode::NOT_FOUND.into_response();
  };
  let page = String::from_utf8_lossy(&page).replacen("</head>", &format!("<style>{VIEWER_STYLE}</style></head>"), 1);
  let headers = [
    (header::CONTENT_TYPE, "text/html; charset=utf-8"),
    (header::CACHE_CONTROL, "no-cache"),
  ];
  (headers, page).into_response()
}

/// The app, which finds the socket and the trace viewer by its address.
fn app_page(query: &str, request: &axum::extract::Request) -> Response {
  if request.uri().query().is_none() {
    return Redirect::temporary(query).into_response();
  }
  let headers = [
    (header::CONTENT_TYPE, "text/html; charset=utf-8"),
    (header::CACHE_CONTROL, "no-store"),
  ];
  (headers, APP).into_response()
}

/// A screenshot, a video or whatever else a test attached. It is a file from the disk of who
/// runs the tests, and may hold a page: it gets to run nothing here.
async fn attached_file(State(roots): State<Arc<FileRoots>>, request: axum::extract::Request) -> Response {
  let mut response = ferridriver_viewer::serve_file(&roots, request).await;
  let headers = response.headers_mut();
  headers.insert(
    header::CONTENT_SECURITY_POLICY,
    header::HeaderValue::from_static("sandbox; default-src 'none'; img-src 'self' data:; media-src 'self'"),
  );
  headers.insert(
    header::X_CONTENT_TYPE_OPTIONS,
    header::HeaderValue::from_static("nosniff"),
  );
  response
}

/// Unguessable websocket path segment. Not a cryptographic identity —
/// it keeps a page on another origin from finding the socket, which is
/// what Playwright's `createGuid` does here too.
fn guid() -> String {
  use std::hash::{BuildHasher, Hasher, RandomState};
  let mut out = String::with_capacity(32);
  for _ in 0..2 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_usize(std::process::id() as usize);
    let _ = write!(out, "{:016x}", hasher.finish());
  }
  out
}

async fn upgrade(State(reception): State<Reception>, headers: axum::http::HeaderMap, ws: WebSocketUpgrade) -> Response {
  // Browsers apply no same-origin policy to websocket handshakes, so a
  // page anywhere could otherwise drive this run.
  match headers.get(header::ORIGIN).map(|value| value.to_str()) {
    None => {},
    Some(Ok(origin)) if ferridriver_types::callers::is_local_origin(origin) => {},
    Some(_) => return StatusCode::FORBIDDEN.into_response(),
  }
  ws.on_upgrade(move |socket| session(socket, reception))
}

async fn session(socket: WebSocket, reception: Reception) {
  use futures::{SinkExt, StreamExt};

  let (mut sink, mut stream) = socket.split();
  let (out, mut queue) = reception.events.subscribe();

  // One queue for both keeps the events of a run ahead of the reply that ends it.
  let writer = tokio::spawn(async move {
    while let Some(message) = queue.recv().await {
      if sink.send(Message::Text(message.into())).await.is_err() {
        break;
      }
    }
  });
  while let Some(Ok(message)) = stream.next().await {
    if let Message::Text(text) = message
      && !reception.hear(&text, &out)
    {
      break;
    }
  }

  drop(out);
  writer.abort();
  let _ = writer.await;
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn guids_differ_between_servers() {
    assert_ne!(guid(), guid());
    assert_eq!(guid().len(), 32);
  }

  #[tokio::test]
  async fn a_name_made_to_resolve_here_gets_no_page() {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let (_server, url) = start(TestServerOptions {
      host: "127.0.0.1".to_string(),
      port: None,
      file_roots: Vec::new(),
    })
    .await
    .unwrap();
    let address = url.trim_start_matches("http://").split('/').next().unwrap();
    let viewer = format!("127.0.0.1:{}", url.split_once("viewer=").unwrap().1);
    for (server, path) in [(address, "/?ws=x"), (&viewer, VIEWER_PAGE)] {
      for (host, status) in [("127.0.0.1", "200"), ("evil.example", "403")] {
        let mut stream = tokio::net::TcpStream::connect(server).await.unwrap();
        let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        assert!(
          answer.starts_with(&format!("HTTP/1.1 {status}")),
          "{path} as {host}: {answer}"
        );
      }
    }
  }

  #[tokio::test]
  async fn the_app_and_the_trace_viewer_have_an_origin_each() {
    let (_server, url) = start(TestServerOptions {
      host: "127.0.0.1".to_string(),
      port: None,
      file_roots: vec![std::env::temp_dir()],
    })
    .await
    .expect("start");
    let (_, query) = url.split_once('?').expect("query");
    let ws = query.strip_prefix("ws=").and_then(|rest| rest.split('&').next());
    assert_eq!(ws.map(str::len), Some(32));
    let viewer = query.split_once("viewer=").expect("viewer").1;
    let own = url
      .split_once('/')
      .and_then(|_| url.rsplit_once(':'))
      .map(|(_, rest)| rest);
    assert!(own.is_some_and(|port| !port.starts_with(viewer)), "{url}");
  }
}
