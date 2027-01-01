use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::sync::Arc;

use super::CdpBrowser;

#[tokio::test]
async fn closing_an_attached_browser_disconnects_retained_protocol_handles() {
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let endpoint = format!("ws://{}", listener.local_addr().unwrap());
  let server = tokio::spawn(async move {
    let (stream, _) = listener.accept().await.unwrap();
    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
    let mut methods = Vec::new();
    while let Some(Ok(message)) = socket.next().await {
      if message.is_close() {
        break;
      }
      if !message.is_text() {
        continue;
      }
      let request: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
      let method = request["method"].as_str().unwrap();
      methods.push(method.to_owned());
      let result = match method {
        "Browser.getVersion" => json!({"product":"Chrome/contract"}),
        "Target.getTargets" => json!({"targetInfos":[]}),
        "Target.createTarget" => json!({"targetId":"page-1"}),
        _ => json!({}),
      };
      socket
        .send(json!({"id":request["id"],"result":result}).to_string().into())
        .await
        .unwrap();
      // A browser connected to with no page is given one, which
      // auto-attach then announces.
      if method == "Target.createTarget" {
        let attached = json!({
          "method": "Target.attachedToTarget",
          "params": {
            "sessionId": "session-1",
            "targetInfo": {"targetId": "page-1", "type": "page", "url": "about:blank"},
            "waitingForDebugger": false,
          },
        });
        socket.send(attached.to_string().into()).await.unwrap();
      }
    }
    methods
  });
  let browser = CdpBrowser::connect(&endpoint).await.unwrap();
  let retained = Arc::clone(&browser.transport);
  browser.close().await.unwrap();
  assert!(
    retained.is_disconnected(),
    "close left retained protocol handles connected"
  );
  assert!(matches!(
    retained
      .send(None, &ferridriver_cdp_proto::browser::GetVersion {})
      .await,
    Err(crate::FerriError::TargetClosed { .. })
  ));
  let methods = tokio::time::timeout(std::time::Duration::from_secs(1), server)
    .await
    .unwrap()
    .unwrap();
  assert!(!methods.iter().any(|method| method == "Browser.close"));
}

#[tokio::test]
async fn connect_resumes_targets_announced_before_auto_attach_response() {
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let url = format!("ws://{}", listener.local_addr().unwrap());
  let (resumed_tx, resumed_rx) = tokio::sync::oneshot::channel();
  let server = tokio::spawn(async move {
    let (stream, _) = listener.accept().await.unwrap();
    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
    let mut resumed_tx = Some(resumed_tx);
    while let Some(Ok(message)) = socket.next().await {
      if !message.is_text() {
        continue;
      }
      let request: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
      let method = request["method"].as_str().unwrap();
      if method == "Target.setAutoAttach" && request.get("sessionId").is_none() {
        socket
          .send(
            json!({
              "method":"Target.attachedToTarget",
              "params":{"sessionId":"worker-session", "waitingForDebugger":true,
                "targetInfo":{"targetId":"worker", "type":"service_worker"}}
            })
            .to_string()
            .into(),
          )
          .await
          .unwrap();
      }
      if method == "Runtime.runIfWaitingForDebugger"
        && request["sessionId"] == "worker-session"
        && let Some(sender) = resumed_tx.take()
      {
        sender.send(()).unwrap();
      }
      let result = match method {
        "Browser.getVersion" => json!({"product":"Chrome/124", "userAgent":"Android"}),
        "Target.getTargets" => json!({"targetInfos":[{"targetId":"page", "type":"page"}]}),
        "Target.attachToTarget" => json!({"sessionId":"page-session"}),
        _ => json!({}),
      };
      socket
        .send(json!({"id":request["id"], "result":result}).to_string().into())
        .await
        .unwrap();
    }
  });
  let browser = CdpBrowser::connect(&url).await.unwrap();
  let resumed = tokio::time::timeout(std::time::Duration::from_secs(2), resumed_rx).await;
  drop(browser);
  server.abort();
  assert!(
    resumed.is_ok(),
    "startup attach event was lost, leaving the worker paused"
  );
  resumed.unwrap().unwrap();
}

#[tokio::test]
async fn dropping_attach_tasks_cancels_their_transport_ownership() {
  let task = tokio::spawn(std::future::pending::<()>());
  let tasks = super::AttachTasks(vec![task.abort_handle()]);
  drop(tasks);
  assert!(task.await.unwrap_err().is_cancelled());
}

#[test]
fn the_utility_wrapper_names_a_missing_engine_before_running_anything() {
  let wrapper = super::UTILITY_EVAL_WRAPPER;
  let refusal = wrapper
    .find(crate::backend::common::ENGINE_MISSING)
    .expect("the wrapper throws the sentinel the backends retry on");
  let evaluate = wrapper.find("us.evaluate(").expect("the wrapper evaluates");
  assert!(refusal < evaluate);
}

/// A browser of one page that answers everything, and what it was sent.
async fn sent_for_a_new_page(revision: &'static str) -> Vec<Value> {
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let endpoint = format!("ws://{}", listener.local_addr().unwrap());
  let server = tokio::spawn(async move {
    let (stream, _) = listener.accept().await.unwrap();
    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
    let mut sent = Vec::new();
    while let Some(Ok(message)) = socket.next().await {
      if message.is_close() {
        break;
      }
      if !message.is_text() {
        continue;
      }
      let request: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
      let result = match request["method"].as_str().unwrap() {
        "Browser.getVersion" => json!({"product": "Chrome/contract", "revision": revision}),
        "Target.getTargets" => json!({"targetInfos": []}),
        "Target.createTarget" => {
          let attached = json!({
            "method": "Target.attachedToTarget",
            "params": {
              "sessionId": "session-1",
              "targetInfo": {"targetId": "page-1", "type": "page", "url": "about:blank"},
              "waitingForDebugger": false,
            },
          });
          socket.send(attached.to_string().into()).await.unwrap();
          json!({"targetId": "page-1"})
        },
        _ => json!({}),
      };
      let answer = json!({"id": request["id"], "sessionId": request["sessionId"], "result": result});
      socket.send(answer.to_string().into()).await.unwrap();
      sent.push(request);
    }
    sent
  });
  let browser = CdpBrowser::connect(&endpoint).await.unwrap();
  browser.new_page("about:blank", None, None).await.unwrap();
  browser.close().await.unwrap();
  tokio::time::timeout(std::time::Duration::from_secs(5), server)
    .await
    .unwrap()
    .unwrap()
}

#[tokio::test]
async fn a_new_page_is_given_no_script_but_the_natives() {
  let sent = sent_for_a_new_page("").await;
  let scripts: Vec<&str> = sent
    .iter()
    .filter_map(|request| match request["method"].as_str()? {
      "Page.addScriptToEvaluateOnNewDocument" => request["params"]["source"].as_str(),
      "Runtime.evaluate" => request["params"]["expression"].as_str(),
      _ => None,
    })
    .collect();
  let pages = sent.iter().filter(|request| request["method"] == "Page.enable").count();
  assert!(pages > 0, "no page was set up");
  assert!(scripts.len() <= pages, "{} scripts for {pages} pages", scripts.len());
  let bytes: usize = scripts.iter().map(|script| script.len()).sum();
  assert!(bytes <= pages * 1024, "{bytes} bytes of script for {pages} pages");
}

fn count(sent: &[Value], method: &str) -> usize {
  sent.iter().filter(|request| request["method"] == method).count()
}

#[tokio::test]
async fn a_new_page_is_given_no_script_where_one_would_make_a_realm() {
  let script = "Page.addScriptToEvaluateOnNewDocument";
  let chrome = sent_for_a_new_page("").await;
  assert_eq!(count(&chrome, script), count(&chrome, "Page.enable"));
  let blood_browser = sent_for_a_new_page("blood-browser 0.1.14").await;
  assert!(count(&blood_browser, "Page.enable") > 0, "no page was set up");
  assert_eq!(count(&blood_browser, script), 0);
}

#[tokio::test]
async fn crashes_are_asked_for_where_they_do_not_come_unasked() {
  let asked = "Inspector.enable";
  assert!(count(&sent_for_a_new_page("").await, asked) > 0);
  assert_eq!(count(&sent_for_a_new_page("blood-browser 0.1.14").await, asked), 0);
}

#[tokio::test]
async fn a_browser_that_the_caller_names_is_attached_to_as_that() {
  use ferridriver_product::products;

  for (named, connections) in [(products::CHROMIUM, 1), (products::LIGHTPANDA, 3)] {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("ws://{}", listener.local_addr().unwrap());
    let accepted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = Arc::clone(&accepted);
    let server = tokio::spawn(async move {
      while let Ok((stream, _)) = listener.accept().await {
        count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        tokio::spawn(async move {
          let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
          while let Some(Ok(message)) = socket.next().await {
            if !message.is_text() {
              continue;
            }
            let request: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
            let result = match request["method"].as_str().unwrap() {
              "Browser.getVersion" => json!({"product": "Chrome/124.0.6367.29"}),
              "Target.getTargets" => json!({"targetInfos": [{"targetId": "page", "type": "page"}]}),
              "Target.attachToTarget" => json!({"sessionId": "page-session"}),
              "Target.createBrowserContext" => json!({"browserContextId": "context"}),
              _ => json!({}),
            };
            let answer = json!({"id": request["id"], "sessionId": request["sessionId"], "result": result});
            if socket.send(answer.to_string().into()).await.is_err() {
              break;
            }
          }
        });
      }
    });
    let browser =
      CdpBrowser::connect_with_options(&endpoint, &rustc_hash::FxHashMap::default(), Some(named), None, false)
        .await
        .unwrap();
    assert_eq!(browser.transport.browser().browser(), named);
    browser.new_context(None).await.unwrap();
    browser.new_context(None).await.unwrap();
    server.abort();
    assert_eq!(
      accepted.load(std::sync::atomic::Ordering::Relaxed),
      connections,
      "{named}"
    );
  }
}
