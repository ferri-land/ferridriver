//! An element of a page, and what can be done to it directly.

use serde_json::Value;

use super::documents::UTILITY;
use super::page::{CONTEXT_WAIT, JugglerPage, Remote};
use crate::error::Result;

#[derive(Clone)]
pub struct JugglerElement {
  page: JugglerPage,
  remote: Remote,
}

impl JugglerElement {
  #[must_use]
  pub fn new(page: JugglerPage, remote: Remote) -> Self {
    Self { page, remote }
  }

  #[must_use]
  pub fn remote(&self) -> &Remote {
    &self.remote
  }

  /// # Errors
  /// When the element is gone or the function throws.
  pub async fn call_js_fn(&self, function: &str) -> Result<()> {
    self.page.call_on(&self.remote, function).await.map(|_| ())
  }

  /// # Errors
  /// When the element is gone or the function throws.
  pub async fn call_js_fn_value(&self, function: &str) -> Result<Option<Value>> {
    self.page.call_on(&self.remote, function).await.map(Some)
  }

  /// [`Self::call_js_fn_value`] where nothing the page put on the element
  /// is seen.
  ///
  /// # Errors
  /// When the element is gone or the function throws.
  pub async fn call_js_fn_value_in_utility(&self, function: &str) -> Result<Option<Value>> {
    let frame = self.page.frame_of(&self.remote)?;
    let utility = self.page.documents.context(Some(&frame), UTILITY, CONTEXT_WAIT).await?;
    let there = self.page.adopt(&self.remote, &utility).await?;
    let result = self.page.call_on(&there, function).await;
    self.page.release(&there).await?;
    result.map(Some)
  }

  /// # Errors
  /// When the element is gone.
  pub async fn scroll_into_view(&self) -> Result<()> {
    self.call_js_fn(crate::backend::SCROLL_INTO_VIEW_IF_NEEDED).await
  }
}
