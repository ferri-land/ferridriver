//! Reading in a live session: its browser is another process's, so the page is read by a
//! script there and its answer comes back as JSON.

use ferridriver_session::ScriptRequest;
use reqwest::Url;
use tokio::time::Instant;

use super::sink::Answer;
use super::visit::{Again, CONSENT_JS, Failed, Plan, Reading, SCROLL_JS, SETTLE_JS, millis};
use crate::cli::{Consent, Output, Ready};
use crate::commands::session::{RunSinks, run_on_session};

const READ_JS: &str = include_str!("session.js");

pub(super) async fn visit(id: &str, url: &Url, plan: &Plan) -> Result<Answer, Failed> {
  let started = Instant::now();
  let timeout = millis(plan.timeout);
  let has = |output| plan.outputs.contains(&output);
  let print = serde_json::json!({
    "printBackground": true, "singlePage": plan.single_page, "outline": true, "tagged": true
  });
  let mut request = ScriptRequest::source(READ_JS);
  request.args = vec![serde_json::json!({
    "url": url.as_str(),
    "wants": {
      "html": has(Output::Html),
      "pdf": has(Output::Pdf).then_some(print),
      "screenshot": has(Output::Screenshot).then(|| serde_json::json!({ "fullPage": plan.full_page })),
    },
    "structured": plan.structured(timeout),
    "extract": plan.extract.as_ref().map(|spec| serde_json::json!({
      "spec": spec.as_written(), "options": plan.extraction(timeout)
    })),
    "settle": SETTLE_JS,
    "scroll": SCROLL_JS,
    "consent": CONSENT_JS,
    "load": {
      "waitUntil": match plan.ready {
        Ready::Settled | Ready::Load => "load",
        Ready::Domcontentloaded => "domcontentloaded",
        Ready::Networkidle => "networkidle",
      },
      "settle": plan.ready == Ready::Settled,
      "timeout": timeout,
      "waitFor": plan.wait_for,
      "screens": plan.scroll.unwrap_or(0),
      "consent": match plan.consent {
        Consent::Keep => None,
        Consent::Accept => Some("accept"),
        Consent::Reject => Some("reject"),
      },
    },
  })];
  let result = run_on_session(id, None, request, true, &RunSinks::default())
    .await
    .map_err(|error| Failed::new("browser", format!("{error:#}"), Again::Never))?;
  match result.outcome {
    ferridriver_script::Outcome::Ok { success } => {
      let reading: Reading = serde_json::from_value(success.value)
        .map_err(|error| Failed::new("browser", error.to_string(), Again::Never))?;
      Ok(reading.into_answer(url, plan, started.elapsed()))
    },
    ferridriver_script::Outcome::Error { error } => Err(Failed::new("browser", error.message, Again::Soon)),
  }
}
