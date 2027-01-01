//! When ferridriver's own scripts go into a page: with the first call that
//! uses them, into the world it is made in, and not before.
//!
//! The browser runs what a session is sent in order, so the script is
//! written right ahead of the call and neither waits for the other.

use std::sync::{Arc, OnceLock};

use ferridriver_cdp_proto::Command as _;
use ferridriver_cdp_proto::page::AddScriptToEvaluateOnNewDocument;
use ferridriver_cdp_proto::runtime::Evaluate;
use serde_json::value::RawValue;

use super::transport::{CdpTransport, Prepared};
use super::{CdpPage, remote};
use crate::backend::common::ENGINE_ATTEMPTS;
use crate::backend::refusal::Refusal;
use crate::error::Result;
use crate::selectors::Scripts;

/// The one thing that goes into every document of a page. The engine works on
/// what the page's scripts work on, so what they may replace is kept for it
/// before they run.
pub(super) fn natives() -> &'static Prepared {
  static NATIVES: OnceLock<Prepared> = OnceLock::new();
  NATIVES.get_or_init(|| {
    Prepared::new(&AddScriptToEvaluateOnNewDocument {
      source: crate::selectors::NATIVES_JS,
      run_immediately: Some(true),
      ..AddScriptToEvaluateOnNewDocument::default()
    })
  })
}

/// `Runtime.evaluate` of one of the scripts, which are long and always the
/// same, so their JSON is made once.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Put {
  expression: &'static RawValue,
  #[serde(skip_serializing_if = "Option::is_none")]
  context_id: Option<i64>,
}

fn in_words(scripts: Scripts) -> Result<&'static RawValue> {
  static UTILITY: OnceLock<Box<RawValue>> = OnceLock::new();
  static ENGINE: OnceLock<Box<RawValue>> = OnceLock::new();
  let kept = if scripts == Scripts::Engine { &ENGINE } else { &UTILITY };
  if let Some(words) = kept.get() {
    return Ok(words);
  }
  let words = serde_json::value::to_raw_value(&scripts.source())?;
  Ok(kept.get_or_init(|| words))
}

/// The execution context an object belongs to, which V8 names in the middle
/// of its id: `<isolate>.<context>.<object>`.
pub(super) fn context_of(object_id: &str) -> Option<i64> {
  let mut parts = object_id.split('.');
  let (Some(_), Some(context), Some(_), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
    return None;
  };
  context.parse().ok()
}

/// See that `context`, or the page's own where that is not known, has
/// `scripts` by the time the next command runs in it.
pub(super) async fn provide(
  transport: &Arc<CdpTransport>,
  session: Option<&str>,
  context: Option<i64>,
  scripts: Scripts,
) -> Result<()> {
  if scripts == Scripts::Nothing {
    return Ok(());
  }
  match context.and_then(|context| transport.scripts_in(session, context)) {
    Some(has) if has >= scripts => return Ok(()),
    Some(_) => {},
    None => {
      let probe = Evaluate {
        expression: scripts.probe(),
        context_id: context,
        return_by_value: Some(true),
        ..Evaluate::default()
      };
      let answer = transport.send(session, &probe).await?;
      if remote::value_of(answer.result, answer.exception_details.as_deref())? == Some(true.into()) {
        return Ok(());
      }
    },
  }
  let put = Put {
    expression: in_words(scripts)?,
    context_id: context,
  };
  transport
    .put_scripts(session, context, scripts, Evaluate::METHOD, &put)
    .await
}

impl CdpPage {
  pub(super) async fn provide(&self, context: Option<i64>, scripts: Scripts) -> Result<()> {
    provide(&self.transport, self.session_id.as_deref(), context, scripts).await
  }

  /// The main world of the main frame, where it has been announced.
  pub(super) fn main_context(&self) -> Option<i64> {
    self.peek_frame_context(self.main_frame_id_or_target())
  }

  /// Run `call` in the main world of `frame`, or of the main frame, with
  /// `scripts` there. In the main frame, a call that came too late for its
  /// document, of which nothing ran, is made in the next one.
  pub(super) async fn with_scripts<T, F>(
    &self,
    frame: Option<&str>,
    scripts: Scripts,
    call: impl Fn(Option<i64>) -> F,
  ) -> Result<T>
  where
    F: Future<Output = Result<T>>,
  {
    let child = frame.filter(|frame| self.peek_main_frame_id().as_deref() != Some(*frame));
    if let Some(frame) = child {
      let context = Some(self.resolve_frame_context(frame).await?);
      self.provide(context, scripts).await?;
      return call(context).await;
    }
    if scripts == Scripts::Nothing {
      return call(frame.and_then(|_| self.main_context())).await;
    }
    let mut attempt = 1;
    loop {
      let context = self.main_context();
      let result = match self.provide(context, scripts).await {
        Ok(()) => call(context).await,
        Err(error) => Err(error),
      };
      match result {
        Err(error) if attempt < ENGINE_ATTEMPTS && Refusal::of(&error) == Some(Refusal::NoDocument) => attempt += 1,
        result => return result,
      }
      if context.is_none() {
        // A window that just opened has yet to get its first document.
        self.resolve_frame_context(self.main_frame_id_or_target()).await?;
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use serde_json::{Value, json};

  use super::super::transport::CdpDispatcher;
  use super::*;

  /// A transport that writes into a queue of one, and a context of it.
  struct Wire {
    transport: Arc<CdpTransport>,
    dispatcher: Arc<CdpDispatcher>,
    queue: tokio::sync::mpsc::Sender<Vec<u8>>,
    written: tokio::sync::mpsc::Receiver<Vec<u8>>,
  }

  const CONTEXT: i64 = 11;

  impl Wire {
    fn new() -> Self {
      let (queue, written) = tokio::sync::mpsc::channel(1);
      let dispatcher = Arc::new(CdpDispatcher::new());
      let transport = Arc::new(CdpTransport::from_pipe(
        queue.clone(),
        Arc::clone(&dispatcher),
        crate::backend::transport_tasks::TransportTasks::new(tokio::sync::watch::channel(false).0, Vec::new()),
      ));
      let wire = Self {
        transport,
        dispatcher,
        queue,
        written,
      };
      wire.tell(&json!({"method": "Runtime.executionContextCreated",
        "params": {"context": {"id": CONTEXT, "auxData": {"frameId": "frame", "isDefault": true}}}}));
      assert_eq!(wire.has(), Some(Scripts::Nothing));
      wire
    }

    fn tell(&self, message: &Value) {
      self.dispatcher.dispatch_message(message.to_string().as_bytes());
    }

    fn has(&self) -> Option<Scripts> {
      self.transport.scripts_in(None, CONTEXT)
    }

    /// A call that uses the engine, as a page makes one.
    async fn call(&self) -> Result<()> {
      provide(&self.transport, None, Some(CONTEXT), Scripts::Engine).await?;
      let call = Evaluate {
        expression: "the call",
        context_id: Some(CONTEXT),
        ..Evaluate::default()
      };
      self.transport.send(None, &call).await.map(|_| ())
    }

    fn take(&mut self) -> Value {
      let written = self.written.try_recv().expect("a command");
      serde_json::from_slice(&written[..written.len() - 1]).expect("JSON")
    }
  }

  fn is_call(command: &Value) -> bool {
    command["params"]["expression"] == "the call"
  }

  #[tokio::test]
  async fn a_mark_is_seen_only_once_the_script_is_queued() {
    let mut wire = Wire::new();
    wire.queue.send(Vec::new()).await.unwrap();
    let transport = Arc::clone(&wire.transport);
    let first = provide(&transport, None, Some(CONTEXT), Scripts::Engine);
    let second = provide(&transport, None, Some(CONTEXT), Scripts::Engine);
    tokio::pin!(first, second);
    assert!(futures::poll!(first.as_mut()).is_pending());
    assert!(futures::poll!(second.as_mut()).is_pending());
    assert_eq!(wire.has(), Some(Scripts::Nothing), "nothing is queued yet");

    wire.written.recv().await.unwrap();
    first.await.unwrap();
    assert_eq!(wire.has(), Some(Scripts::Engine));
    assert!(!is_call(&wire.take()));
    second.await.unwrap();
    assert!(wire.written.try_recv().is_err(), "the script went in twice");
    assert_eq!(wire.dispatcher.pending_count(), 1);
  }

  #[tokio::test]
  async fn a_call_made_at_the_same_time_follows_the_script() {
    let mut wire = Wire::new();
    let written = {
      let (one, other) = (wire.call(), wire.call());
      tokio::pin!(one, other);
      assert!(futures::poll!(one.as_mut()).is_pending());
      assert!(futures::poll!(other.as_mut()).is_pending());
      wire.has()
    };
    assert_eq!(written, Some(Scripts::Engine));
    assert!(!is_call(&wire.take()), "a call was ahead of the script it uses");
  }

  #[tokio::test]
  async fn a_refused_script_leaves_no_mark_however_soon_it_is_refused() {
    let mut wire = Wire::new();
    for _ in 0..2 {
      provide(&wire.transport, None, Some(CONTEXT), Scripts::Engine)
        .await
        .unwrap();
      // The refusal is here before the task that waits for it has run.
      let id = wire.take()["id"].clone();
      wire.tell(&json!({"id": id, "error": {"message": "Cannot find context with specified id"}}));
      assert_eq!(wire.has(), Some(Scripts::Engine));
      tokio::task::yield_now().await;
      assert_eq!(wire.has(), Some(Scripts::Nothing));
    }
  }

  #[tokio::test]
  async fn a_script_that_was_not_written_leaves_no_mark() {
    let mut wire = Wire::new();
    wire.written.close();
    provide(&wire.transport, None, Some(CONTEXT), Scripts::Engine)
      .await
      .unwrap_err();
    assert_eq!(wire.has(), Some(Scripts::Nothing));
    assert_eq!(wire.dispatcher.pending_count(), 0);
  }

  #[test]
  fn an_object_tells_its_context() {
    assert_eq!(context_of("-7823642783.12.3"), Some(12));
    assert_eq!(context_of("node-12"), None);
    assert_eq!(context_of("1.2"), None);
    assert_eq!(context_of("1.2.3.4"), None);
  }
}
