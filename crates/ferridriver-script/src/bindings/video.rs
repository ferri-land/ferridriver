//! `VideoJs` — `QuickJS` binding for [`ferridriver::Video`].
//!
//! Mirrors Playwright's client-side `Video` class from
//! `packages/playwright-core/src/client/video.ts` and
//! the public-type contract in
//! `packages/playwright-core/types/types.d.ts`:
//! sync construction, async `path()` / `saveAs()` / `delete()` that
//! block until the owning page closes and the encoder finalises.

use std::sync::Arc;

use crate::bindings::convert::FerriResultCtxExt;
use ferridriver::Video as CoreVideo;

#[ferrijs::class(rename = "Video")]
pub struct VideoJs {
  inner: Arc<CoreVideo>,
}

impl VideoJs {
  #[must_use]
  pub fn new(inner: Arc<CoreVideo>) -> Self {
    Self { inner }
  }
}

#[ferrijs::methods]
impl VideoJs {
  /// Playwright: `video.path(): Promise<string>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the recording failed or its page is gone without one.
  #[js(rename = "path")]
  pub async fn path(&self, ctx: ferrijs::js::Ctx<'_>) -> ferrijs::js::Result<String> {
    let path = self.inner.path().await.into_js_with(&ctx)?;
    Ok(path.to_string_lossy().into_owned())
  }

  /// Playwright: `video.saveAs(path: string): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `PermissionDeniedError` when the realm's write grant refuses `path`, or the core
  /// error when the recording cannot be copied there.
  #[js(rename = "saveAs")]
  pub async fn save_as(&self, ctx: ferrijs::js::Ctx<'_>, path: String) -> ferrijs::js::Result<()> {
    crate::bindings::convert::writable(&ctx, std::path::Path::new(&path))?;
    self.inner.save_as(path).await.into_js_with(&ctx)
  }

  /// Playwright: `video.delete(): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the recording cannot be deleted.
  #[js(rename = "delete")]
  pub async fn delete(&self, ctx: ferrijs::js::Ctx<'_>) -> ferrijs::js::Result<()> {
    self.inner.delete().await.into_js_with(&ctx)
  }
}
