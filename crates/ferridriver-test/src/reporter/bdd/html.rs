//! `cucumber-html`: the report of Cucumber's own `html-formatter`, whose page
//! reads the messages of the run that are written into it.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Read as _, Write};
use std::path::PathBuf;

use super::attachments::Attachments;
use super::envelopes::Envelopes;
use crate::reporter::base::str_option;
use crate::reporter::{Reporter, ReporterEvent};

const SCRIPT: &[u8] = include_bytes!("html-formatter/main.js.gz");
const STYLES: &str = include_str!("html-formatter/main.css");
const ICON: &str = include_str!("html-formatter/icon.url");

pub struct CucumberHtmlReporter {
  output_path: PathBuf,
  title: String,
  envelopes: Envelopes,
  page: Option<BufWriter<File>>,
  told: bool,
  error: Option<std::io::Error>,
}

impl CucumberHtmlReporter {
  #[must_use]
  pub fn new(output_path: PathBuf) -> Self {
    Self {
      output_path,
      title: "Cucumber".to_string(),
      envelopes: Envelopes::default(),
      page: None,
      told: false,
      error: None,
    }
  }

  #[must_use]
  pub fn with_options(mut self, options: &BTreeMap<String, serde_json::Value>) -> Self {
    let attachments = Attachments::configured("cucumber-html", options, &self.output_path);
    self.envelopes = Envelopes::new(attachments);
    if let Some(title) = str_option(options, "title") {
      self.title = title;
    }
    self
  }

  /// The page, which is begun when there is something to put in it.
  fn page(&mut self) -> std::io::Result<&mut BufWriter<File>> {
    if self.page.is_none() {
      if let Some(parent) = self.output_path.parent() {
        std::fs::create_dir_all(parent)?;
      }
      let mut page = BufWriter::new(File::create(&self.output_path)?);
      let title = self.title.replace('&', "&amp;").replace('<', "&lt;");
      write!(
        page,
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<title>{title}</title>\n<meta \
         content=\"text/html;charset=utf-8\" http-equiv=\"Content-Type\">\n<meta name=\"viewport\" \
         content=\"width=device-width, initial-scale=1.0\">\n<link rel=\"icon\" href=\"{}\">\n<style>\n{STYLES}\n\
         </style>\n</head>\n<body>\n<div id=\"content\"></div>\n<script>\nwindow.CUCUMBER_MESSAGES = [",
        ICON.trim()
      )?;
      self.page = Some(page);
    }
    self
      .page
      .as_mut()
      .ok_or_else(|| std::io::Error::other("the page was not begun"))
  }

  fn add(&mut self, envelope: &serde_json::Value) -> std::io::Result<()> {
    // A `<` could end the script the messages stand in.
    let message = envelope.to_string().replace('<', "\\u003C");
    let comma = if std::mem::replace(&mut self.told, true) {
      ","
    } else {
      ""
    };
    write!(self.page()?, "{comma}\n{message}")
  }

  fn close(&mut self) -> std::io::Result<()> {
    let mut script = Vec::new();
    flate2::read::GzDecoder::new(SCRIPT).read_to_end(&mut script)?;
    let page = self.page()?;
    page.write_all(b"\n];\n</script>\n<script>\n")?;
    page.write_all(&script)?;
    page.write_all(b"\n</script>\n</body>\n</html>\n")?;
    page.flush()
  }
}

#[async_trait::async_trait]
impl Reporter for CucumberHtmlReporter {
  async fn on_event(&mut self, event: &ReporterEvent) {
    for envelope in self.envelopes.of(event) {
      if self.error.is_none() {
        self.error = self.add(&envelope).err();
      }
    }
  }

  async fn finalize(&mut self) -> Result<(), crate::reporter::ReportError> {
    if let Some(error) = self.error.take() {
      return Err(error.into());
    }
    self.envelopes.sweep();
    self.close()?;
    tracing::info!("Cucumber HTML report written to {}", self.output_path.display());
    Ok(())
  }
}
