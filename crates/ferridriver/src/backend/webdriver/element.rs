use ferridriver_webdriver_proto::element::{Clear, ElementReference, SendKeys};
use serde_json::{Value, json};

use super::page::WebDriverPage;
use crate::error::Result;

pub struct WebDriverElement {
  pub(crate) page: WebDriverPage,
  pub(crate) reference: ElementReference,
}

impl WebDriverElement {
  /// # Errors
  ///
  /// Returns an error when the `WebDriver` `POST /session/{id}/element/{element id}/value` command
  /// (or `/clear` when `paths` is empty) fails, for example when the element reference is stale.
  pub async fn set_input_files(&self, paths: &[String]) -> Result<()> {
    if paths.is_empty() {
      self
        .page
        .send(&Clear {
          element: &self.reference,
        })
        .await?;
    } else {
      self.type_str(&paths.join("\n")).await?;
    }
    Ok(())
  }

  #[must_use]
  pub fn new(page: WebDriverPage, id: String) -> Self {
    Self {
      page,
      reference: id.into(),
    }
  }

  /// # Errors
  ///
  /// Returns an error when the `WebDriver` `POST /session/{id}/execute/sync` command fails, for
  /// example when the element reference is stale, and `FerriError::Evaluation` when the function
  /// throws.
  pub async fn call_js_fn_value(&self, function: &str) -> Result<Option<Value>> {
    let value = self
      .page
      .execute_script(
        &format!("return ({function}).call(arguments[0], arguments[0]);"),
        vec![json!(self.reference)],
      )
      .await?;
    Ok(Some(value))
  }

  /// # Errors
  ///
  /// Forwards the error from `call_js_fn_value`.
  pub async fn call_js_fn(&self, function: &str) -> Result<()> {
    self.call_js_fn_value(function).await?;
    Ok(())
  }

  /// # Errors
  ///
  /// Forwards the error from `call_js_fn` when the `WebDriver` `POST /session/{id}/execute/sync`
  /// command that scrolls the element fails.
  pub async fn scroll_into_view(&self) -> Result<()> {
    self.call_js_fn(crate::backend::SCROLL_INTO_VIEW_IF_NEEDED).await
  }

  /// # Errors
  ///
  /// Returns an error when the `WebDriver` `POST /session/{id}/element/{element id}/value` command
  /// fails, for example when the element is stale or not interactable.
  pub async fn type_str(&self, text: &str) -> Result<()> {
    self
      .page
      .send(&SendKeys {
        element: &self.reference,
        text,
        value: None,
      })
      .await?;
    Ok(())
  }
}
