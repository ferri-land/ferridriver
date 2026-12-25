//! `QuickJS` binding for `ferridriver::Disposable` — mirrors Playwright's
//! `Disposable` / `DisposableStub` (`client/disposable.ts`). Returned from
//! `page.route` / `page.addInitScript` (and context equivalents); `dispose()`
//! reverses the registration, `remove()` is an alias.
use crate::bindings::convert::FerriResultCtxExt;
use std::sync::Arc;

#[ferrijs::class(rename = "Disposable")]
pub struct DisposableJs {
  inner: Arc<ferridriver::Disposable>,
}

impl DisposableJs {
  #[must_use]
  pub fn new(inner: ferridriver::Disposable) -> Self {
    Self { inner: Arc::new(inner) }
  }
}

#[ferrijs::methods]
impl DisposableJs {
  /// Reverse the registration. Idempotent — repeat calls are no-ops.
  ///
  /// # Errors
  ///
  /// Rejects with the core error under its Playwright name when the
  /// backend fails to reverse the registration.
  #[js(rename = "dispose")]
  pub async fn dispose(&self, ctx: ferrijs::js::Ctx<'_>) -> ferrijs::js::Result<()> {
    let inner = Arc::clone(&self.inner);
    inner.dispose().await.into_js_with(&ctx)
  }

  /// Alias for `dispose()`.
  ///
  /// # Errors
  ///
  /// As `dispose()`.
  #[js(rename = "remove")]
  pub async fn remove(&self, ctx: ferrijs::js::Ctx<'_>) -> ferrijs::js::Result<()> {
    let inner = Arc::clone(&self.inner);
    inner.dispose().await.into_js_with(&ctx)
  }
}
