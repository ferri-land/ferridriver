//! Reporters of extensions, as the runner has any other.

use std::path::PathBuf;
use std::sync::Arc;

use ferridriver_test::config::{ReporterConfig, RunConfig};
use ferridriver_test::reporter::{ReportError, Reporter, ReporterEvent, ReporterFactory, ReporterMode};
use serde_json::Value as Json;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::host::Host;

/// Realms are of a session, and a run of tests is one.
const SESSION: &str = "reporter";

/// Makes the reporters that extensions have, called `<extension>_<reporter>`, and
/// asks another factory for the rest.
pub struct ExtensionReporters {
  host: Arc<Host>,
  others: Option<Arc<dyn ReporterFactory>>,
}

impl ExtensionReporters {
  #[must_use]
  pub fn new(host: Arc<Host>, others: Option<Arc<dyn ReporterFactory>>) -> Self {
    Self { host, others }
  }
}

impl Host {
  /// Which extension has the reporter `name`, and where in its declaration.
  fn reporter(&self, name: &str) -> Option<(usize, usize)> {
    let (extension, reporter) = name.split_once('_')?;
    let at = self.extensions().iter().position(|known| known.name == extension)?;
    let declared = &self.extensions()[at].program.declaration().reporters;
    let index = declared.iter().position(|known| known.name == reporter)?;
    Some((at, index))
  }

  /// Whether an extension has a reporter of this name.
  #[must_use]
  pub fn has_reporter(&self, name: &str) -> bool {
    self.reporter(name).is_some()
  }
}

impl ReporterFactory for ExtensionReporters {
  fn create(&self, entry: &ReporterConfig, config: &RunConfig, mode: ReporterMode) -> Option<Box<dyn Reporter>> {
    let Some((extension, index)) = self.host.reporter(&entry.name) else {
      return self.others.as_ref()?.create(entry, config, mode);
    };
    let (events, queue) = mpsc::unbounded_channel();
    let options = Json::Object(entry.options.clone().into_iter().collect());
    let telling = tokio::spawn(tell(Arc::clone(&self.host), (extension, index), options, queue));
    Some(Box::new(ExtensionReporter {
      name: entry.name.clone(),
      artifacts: config.output_dir.clone(),
      events: Some(events),
      telling: Some(telling),
    }))
  }
}

/// Tell it of one event after another. The run does not wait for it before its end.
async fn tell(
  host: Arc<Host>,
  (extension, index): (usize, usize),
  options: Json,
  mut events: mpsc::UnboundedReceiver<Json>,
) -> Result<(), String> {
  let extension = &host.extensions()[extension];
  let instance = host.instance(SESSION, extension);
  let mut first = Ok(());
  while let Some(event) = events.recv().await {
    if let Err(problem) = instance.report(index, event, options.clone()).await
      && first.is_ok()
    {
      first = Err(problem);
    }
  }
  first
}

struct ExtensionReporter {
  name: String,
  artifacts: PathBuf,
  events: Option<mpsc::UnboundedSender<Json>>,
  telling: Option<JoinHandle<Result<(), String>>>,
}

#[async_trait::async_trait]
impl Reporter for ExtensionReporter {
  async fn on_event(&mut self, event: &ReporterEvent) {
    if let Some(events) = &self.events {
      // It is only closed when the task is gone, which the end of the run tells of.
      let _ = events.send(ferridriver_test::ui_wire::reporter_event_to_json(
        event,
        &self.artifacts,
      ));
    }
  }

  async fn finalize(&mut self) -> Result<(), ReportError> {
    self.events = None;
    let Some(telling) = self.telling.take() else {
      return Ok(());
    };
    let told = telling.await.map_err(|error| error.to_string()).and_then(|told| told);
    told.map_err(|problem| ReportError(format!("the reporter `{}`: {problem}", self.name)))
  }
}
