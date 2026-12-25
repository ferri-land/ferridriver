//! `CredentialsJs`: `QuickJS` binding for `context.credentials`, the
//! context's virtual WebAuthn authenticator (Playwright `Credentials`).

use ferridriver::credentials::{CredentialCreateOptions, CredentialFilter, Credentials};
use ferrijs::js::{Ctx, Opt, Value};

use crate::bindings::convert::{FerriResultCtxExt, serde_from_js, serde_to_js};

#[ferrijs::class(rename = "Credentials")]
pub struct CredentialsJs {
  inner: Credentials,
}

impl CredentialsJs {
  #[must_use]
  pub fn new(inner: Credentials) -> Self {
    Self { inner }
  }
}

fn bag<'js, T: Default + serde::de::DeserializeOwned>(
  ctx: &Ctx<'js>,
  value: Opt<Value<'js>>,
) -> ferrijs::js::Result<T> {
  match value.0 {
    Some(v) if !v.is_undefined() && !v.is_null() => serde_from_js(ctx, v),
    _ => Ok(T::default()),
  }
}

#[ferrijs::methods]
impl CredentialsJs {
  /// Playwright: `credentials.create(rpId, options?)`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed options bag, or the core error when the authenticator
  /// cannot create the credential.
  #[js(rename = "create")]
  pub async fn create<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: Ctx<'js>,
    rp_id: String,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<Value<'js>> {
    call_site
      .scope(async move {
        let options: CredentialCreateOptions = bag(&ctx, options)?;
        let credential = self.inner.create(&rp_id, options).await.into_js_with(&ctx)?;
        serde_to_js(&ctx, &credential)
      })
      .await
  }

  /// Playwright: `credentials.get(options?)`.
  ///
  /// # Errors
  ///
  /// Rejects with a `TypeError` for a malformed filter.
  #[js(rename = "get")]
  pub async fn get<'js>(
    &self,
    call_site: crate::bindings::CallSite,
    ctx: Ctx<'js>,
    options: Opt<Value<'js>>,
  ) -> ferrijs::js::Result<Value<'js>> {
    call_site
      .scope(async move {
        let filter: CredentialFilter = bag(&ctx, options)?;
        serde_to_js(&ctx, &self.inner.get(filter).await)
      })
      .await
  }

  /// Playwright: `credentials.delete(id)`.
  #[js(rename = "delete")]
  pub async fn delete(&self, call_site: crate::bindings::CallSite, id: String) {
    call_site.scope(self.inner.delete(&id)).await;
  }

  /// Playwright: `credentials.install()`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the virtual authenticator cannot be installed.
  #[js(rename = "install")]
  pub async fn install(&self, call_site: crate::bindings::CallSite, ctx: Ctx<'_>) -> ferrijs::js::Result<()> {
    call_site
      .scope(async move { self.inner.install().await.into_js_with(&ctx) })
      .await
  }
}
