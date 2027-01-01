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
use crate::error::{FerriError, Result};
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
  let refused = {
    let transport = Arc::downgrade(transport);
    let session = session.map(str::to_owned);
    move |error: FerriError| {
      tracing::debug!(target: "ferridriver::cdp", %error, ?scripts, "a script did not go into its page");
      if let (Some(transport), Some(context)) = (transport.upgrade(), context) {
        transport.set_scripts_in(session.as_deref(), context, Scripts::Nothing);
      }
    }
  };
  transport.write_ahead(session, Evaluate::METHOD, &put, refused).await?;
  if let Some(context) = context {
    transport.set_scripts_in(session, context, scripts);
  }
  Ok(())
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
      self.provide(context, scripts).await?;
      match call(context).await {
        Err(error) if attempt < ENGINE_ATTEMPTS && Refusal::of(&error) == Some(Refusal::NoDocument) => attempt += 1,
        result => return result,
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn an_object_tells_its_context() {
    assert_eq!(context_of("-7823642783.12.3"), Some(12));
    assert_eq!(context_of("node-12"), None);
    assert_eq!(context_of("1.2"), None);
    assert_eq!(context_of("1.2.3.4"), None);
  }
}
