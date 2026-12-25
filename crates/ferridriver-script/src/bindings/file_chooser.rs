//! `FileChooserJs` — `QuickJS` binding for
//! [`ferridriver::file_chooser::FileChooser`].
//!
//! Mirrors Playwright's client-side `FileChooser` class from
//! `packages/playwright-core/src/client/fileChooser.ts`:
//! sync `element()` / `isMultiple()` accessors + async
//! `setFiles(files, options?)`.

use ferridriver::file_chooser::FileChooser as CoreFileChooser;

use crate::bindings::convert::FerriResultCtxExt;

#[ferrijs::class(rename = "FileChooser")]
pub struct FileChooserJs {
  inner: CoreFileChooser,
}

impl FileChooserJs {
  #[must_use]
  pub fn new(inner: CoreFileChooser) -> Self {
    Self { inner }
  }
}

#[ferrijs::methods]
impl FileChooserJs {
  /// Playwright: `fileChooser.element(): ElementHandle`.
  #[js(rename = "element")]
  #[must_use]
  pub fn element(&self) -> crate::bindings::element_handle::ElementHandleJs {
    crate::bindings::element_handle::ElementHandleJs::new(self.inner.element().clone())
  }

  /// Playwright: `fileChooser.isMultiple(): boolean`.
  #[js(rename = "isMultiple")]
  #[must_use]
  pub fn is_multiple(&self) -> bool {
    self.inner.is_multiple()
  }

  /// Playwright: `fileChooser.page(): Page`. Derived from the captured
  /// element's owning page.
  ///
  /// # Errors
  ///
  /// Throws when the page's object cannot be created or restored in this context.
  #[js(rename = "page")]
  pub fn page<'js>(
    &self,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine hands a method its `Ctx` by value"
    )]
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Class<'js, crate::bindings::page::PageJs>> {
    crate::bindings::identity::page_object(&ctx, self.inner.page().clone())
  }

  /// Playwright: `fileChooser.setFiles(files, options?): Promise<void>`.
  /// Accepts the full `string | string[] | FilePayload | FilePayload[]`
  /// union — delegates through the captured `ElementHandle`'s
  /// `setInputFiles`, which reuses the path/payload plumbing.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed `files` or options bag, a `PermissionDeniedError` for
  /// a path outside the realm's read grant, or the core error when the files cannot be set.
  #[js(rename = "setFiles")]
  pub async fn set_files<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
    files: ferrijs::js::Value<'js>,
    options: ferrijs::js::Opt<ferrijs::js::Value<'js>>,
  ) -> ferrijs::js::Result<()> {
    let files = crate::bindings::convert::parse_input_files(&ctx, files)?;
    let opts = crate::bindings::convert::parse_set_input_files_options(&ctx, options)?;
    self.inner.set_files(files).maybe_options(opts).await.into_js_with(&ctx)
  }
}
