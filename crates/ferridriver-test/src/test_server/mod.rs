//! The test server: what UI mode talks to.
//!
//! `test --ui`, `bdd --ui` and `rust-test --ui` all serve one app, whose
//! source is in this crate's `ui/`, and answer the protocol of Playwright's
//! own test server: a small JSON-RPC over one websocket
//! (`testServerInterface.ts`). The same protocol backs Playwright's VS Code
//! extension, so anything that drives Playwright this way drives a
//! ferridriver run too.
//!
//! Shape of it:
//!
//! ```text
//!   GET  /?ws=<guid>&viewer=<port>  -> the app
//!   GET  /file?path=                -> what a test left behind
//!   WS   /<guid>                    -> { id, method, params } / { id, result }
//!                                      plus server events { method, params }
//!   viewer port: GET /trace/*       -> Playwright's trace viewer + trace files
//! ```
//!
//! The trace viewer shows the pages under test, so it has a port and with it
//! an origin of its own, as in Playwright since 1.66: nothing in a trace can
//! reach the socket that runs tests.
//!
//! Requests are handed to the run loop one at a time ([`Request`]); events
//! flow back to every connected client. The server remembers what it told of
//! each test, so a client that comes later, or again, can ask for it.
//!
//! The tests of `rust-test` are in binaries that `cargo` builds. Each of them
//! speaks the same protocol to the command that started it ([`harness`]),
//! which passes on what the app asks and what they answer. That is why all of
//! this but [`web`] is in every binary with tests.

pub mod driver;
pub mod harness;
pub mod pauses;
pub mod tele;
#[cfg(feature = "ui-server")]
pub mod web;

use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

/// One client call, waiting for the run loop to answer it.
pub struct Request {
  pub method: String,
  pub params: Value,
  reply: Option<oneshot::Sender<Result<Value, String>>>,
}

impl Request {
  /// Answer the call. Dropping a request without answering replies with
  /// an error, so a client is never left waiting on a method the loop
  /// chose not to handle.
  pub fn respond(mut self, result: Value) {
    if let Some(reply) = self.reply.take() {
      let _ = reply.send(Ok(result));
    }
  }

  pub fn fail(mut self, message: impl Into<String>) {
    if let Some(reply) = self.reply.take() {
      let _ = reply.send(Err(message.into()));
    }
  }

  /// A `params` field as a string list (`locations`, `testIds`, …).
  #[must_use]
  pub fn string_list(&self, key: &str) -> Vec<String> {
    self.params.get(key).and_then(Value::as_array).map_or_default(|values| {
      values
        .iter()
        .filter_map(|v| v.as_str().map(ToString::to_string))
        .collect()
    })
  }

  /// A `params` field as a string.
  #[must_use]
  pub fn string(&self, key: &str) -> Option<String> {
    self.params.get(key).and_then(Value::as_str).map(ToString::to_string)
  }

  /// A `params` field as a bool.
  #[must_use]
  pub fn flag(&self, key: &str) -> bool {
    self.bool(key).unwrap_or(false)
  }

  /// A `params` field as a bool, absent when the client did not send it
  /// — `headed: false` means headless, not "unspecified".
  #[must_use]
  pub fn bool(&self, key: &str) -> Option<bool> {
    self.params.get(key).and_then(Value::as_bool)
  }

  /// A `params` field as a whole number (`maxFailures`, `timeout`).
  #[must_use]
  pub fn number(&self, key: &str) -> Option<u64> {
    self.params.get(key).and_then(Value::as_u64)
  }
}

impl Drop for Request {
  fn drop(&mut self) {
    if let Some(reply) = self.reply.take() {
      let _ = reply.send(Err(format!("{} is not supported", self.method)));
    }
  }
}

/// Fan-out of server events to every connected client.
///
/// One unbounded queue per client rather than a broadcast channel: the
/// client is a state machine (it rebuilds the run from these events), so
/// a dropped `onTestEnd` does not degrade its view — it corrupts it. A
/// slow client grows its own queue and nobody else waits.
#[derive(Clone, Default)]
pub struct Events {
  clients: Arc<std::sync::Mutex<Vec<mpsc::UnboundedSender<String>>>>,
  results: Arc<std::sync::Mutex<Results>>,
}

/// What was told of each test since it last began.
#[derive(Default)]
struct Results {
  /// By the test, with the number of the run that they are of.
  of_tests: FxHashMap<String, (Value, Vec<Value>)>,
}

impl Results {
  fn record(&mut self, event: &Value) {
    let method = event["method"].as_str().unwrap_or_default();
    let params = &event["params"];
    let id = params["testId"].as_str().or_else(|| params["test"]["testId"].as_str());
    let Some(id) = id else { return };
    // Attempts and repetitions stand beside each other, and another run replaces them.
    if method == "onTestBegin" {
      let run = &params["result"]["ferridriver"]["run"];
      if self.of_tests.get(id).is_none_or(|(known, _)| known != run) {
        self.of_tests.insert(id.to_owned(), (run.clone(), Vec::new()));
      }
    }
    if let Some((_, told)) = self.of_tests.get_mut(id) {
      told.push(event.clone());
    }
  }
}

impl Events {
  /// Everything that was told of the tests that have run, for a client that was not there.
  fn results(&self) -> Vec<Value> {
    let results = self.results.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    results.of_tests.values().flat_map(|(_, told)| told).cloned().collect()
  }

  /// Forget the results, and have every client do so.
  fn clear_results(&self) {
    *self.results.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Results::default();
    self.send("resultsCleared", json!({}));
  }

  /// Forget the results of tests that are not among `ids`, which are gone.
  pub fn keep_results_of(&self, ids: &FxHashSet<String>) {
    let mut results = self.results.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    results.of_tests.retain(|id, _| ids.contains(id));
  }

  /// Register a client, receiving everything sent from now on.
  fn subscribe(&self) -> (mpsc::UnboundedSender<String>, mpsc::UnboundedReceiver<String>) {
    let (tx, rx) = mpsc::unbounded_channel();
    self
      .clients
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner)
      .push(tx.clone());
    (tx, rx)
  }

  /// Send one protocol event (`report`, `stdio`, `testFilesChanged`, …).
  pub fn send(&self, method: &str, params: Value) {
    let mut envelope = serde_json::Map::new();
    envelope.insert("method".to_string(), Value::from(method));
    envelope.insert("params".to_string(), params);
    let message = Value::Object(envelope).to_string();
    let mut clients = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // Disconnected clients are dropped here rather than tracked
    // separately — a send to a closed queue is how we learn of them.
    clients.retain(|client| client.send(message.clone()).is_ok());
  }

  /// Send one teleReporter event, wrapped as the `report` event the UI
  /// feeds to its receiver.
  pub fn report(&self, event: Value) {
    let mut results = self.results.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    results.record(&event);
    drop(results);
    self.send("report", event);
  }
}

/// Calls to answer, and whom to tell what happens.
pub struct TestServer {
  /// Client calls, in arrival order.
  pub requests: mpsc::UnboundedReceiver<Request>,
  pub events: Events,
}

/// Where clients of a [`TestServer`] are heard, whatever they are connected by.
#[derive(Clone)]
struct Reception {
  requests: mpsc::UnboundedSender<Request>,
  events: Events,
}

impl TestServer {
  fn new() -> (Self, Reception) {
    let (to_requests, requests) = mpsc::unbounded_channel();
    let events = Events::default();
    let reception = Reception {
      requests: to_requests,
      events: events.clone(),
    };
    (Self { requests, events }, reception)
  }
}

impl Reception {
  /// Take one message of the client that is answered on `out`. False once nobody serves.
  fn hear(&self, message: &str, out: &mpsc::UnboundedSender<String>) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(message) else {
      return true;
    };
    let (Some(id), Some(method)) = (value.get("id").cloned(), value.get("method").and_then(Value::as_str)) else {
      return true;
    };
    // Asked at any time, also while tests run.
    let remembered = match method {
      "results" => Some(json!({ "report": self.events.results() })),
      "clearResults" => {
        self.events.clear_results();
        Some(json!({}))
      },
      _ => None,
    };
    if let Some(result) = remembered {
      let _ = out.send(json!({ "id": id, "result": result }).to_string());
      return true;
    }
    let (reply, answered) = oneshot::channel();
    let request = Request {
      method: method.to_string(),
      params: value.get("params").cloned().unwrap_or_else(|| json!({})),
      reply: Some(reply),
    };
    if self.requests.send(request).is_err() {
      return false;
    }
    let out = out.clone();
    // Awaited aside: `runTests` is not answered until the run is over, and the client goes on
    // talking in the meantime.
    tokio::spawn(async move {
      let response = match answered.await {
        Ok(Ok(result)) => json!({ "id": id, "result": result }),
        Ok(Err(error)) => json!({ "id": id, "error": error }),
        Err(_) => json!({ "id": id, "error": "test server is shutting down" }),
      };
      let _ = out.send(response.to_string());
    });
    true
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_dropped_request_answers_rather_than_stranding_the_client() {
    let (tx, rx) = oneshot::channel();
    {
      let _request = Request {
        method: "clearCache".to_string(),
        params: json!({}),
        reply: Some(tx),
      };
    }
    let answer = rx.blocking_recv().expect("answered");
    assert!(answer.is_err(), "dropped requests must report, not hang");
  }

  #[test]
  fn params_read_the_shapes_the_ui_sends() {
    let request = Request {
      method: "runTests".to_string(),
      params: json!({ "testIds": ["a", "b"], "grep": "smoke", "headed": true }),
      reply: None,
    };
    assert_eq!(request.string_list("testIds"), vec!["a", "b"]);
    assert_eq!(request.string("grep").as_deref(), Some("smoke"));
    assert!(request.flag("headed"));
    assert!(!request.flag("missing"));
    assert_eq!(request.string_list("locations"), [] as [String; 0]);
  }

  #[tokio::test]
  async fn every_client_gets_every_event() {
    let events = Events::default();
    let (_, mut first) = events.subscribe();
    let (_, mut second) = events.subscribe();
    events.report(json!({ "method": "onBegin" }));
    events.send("stdio", json!({ "type": "stdout", "text": "hi" }));

    for client in [&mut first, &mut second] {
      let report: Value = serde_json::from_str(&client.recv().await.expect("report")).expect("json");
      assert_eq!(report["method"], "report");
      assert_eq!(report["params"]["method"], "onBegin");
      let stdio: Value = serde_json::from_str(&client.recv().await.expect("stdio")).expect("json");
      assert_eq!(stdio["method"], "stdio");
    }
  }

  #[tokio::test]
  async fn a_disconnected_client_is_forgotten_without_stalling_the_rest() {
    let events = Events::default();
    let (_, gone) = events.subscribe();
    let (_, mut alive) = events.subscribe();
    drop(gone);

    events.report(json!({ "method": "onEnd" }));
    assert!(alive.recv().await.is_some(), "a live client still gets its event");
    assert_eq!(
      events
        .clients
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .len(),
      1,
      "the closed client is dropped from the fan-out"
    );
  }

  fn began(run: u32) -> Value {
    json!({ "method": "onTestBegin", "params": { "testId": "t", "result": { "ferridriver": { "run": run } } } })
  }

  #[test]
  fn results_are_those_of_the_last_run_with_its_retries() {
    let events = Events::default();
    let ended = json!({ "method": "onTestEnd", "params": { "test": { "testId": "t" } } });
    for event in [began(1), ended.clone(), began(2), ended.clone(), began(2), ended] {
      events.report(event);
    }
    assert_eq!(events.results().len(), 4);
    events.keep_results_of(&FxHashSet::default());
    assert!(events.results().is_empty(), "its test is gone");
  }
}
