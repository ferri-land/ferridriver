//! Secrets that an extension can send and never sees.
//!
//! It is given a handle for each. Where one stands in a header of a request, the
//! value takes its place on the way out, and only to the origins that the user named
//! for that secret.

use std::sync::{Arc, OnceLock};

use ferridriver::http_client::{FetchError, NetPolicy, RedirectMode};
use ferridriver::secret_fill::ScopedSecretStore;
use ferridriver_script::bindings::net_policy::SessionFetch;
use ferrijs::fetch::{FetchBackend, FetchFuture, FetchRequest};
use ferrijs::js::Ctx;

/// Unguessable, so that no text an extension happens to send is taken for one.
fn handle(name: &str) -> String {
  static NONCE: OnceLock<String> = OnceLock::new();
  let nonce = NONCE.get_or_init(|| {
    use std::hash::BuildHasher as _;
    // Seeded by the system for each of them.
    let random = || std::collections::hash_map::RandomState::new().hash_one(0);
    format!("secret-{:016x}{:016x}", random(), random())
  });
  format!("{{{{{nonce}:{name}}}}}")
}

pub(crate) fn handles(names: &[String]) -> Vec<(String, String)> {
  names.iter().map(|name| (name.clone(), handle(name))).collect()
}

pub(crate) struct SecretFetch {
  inner: SessionFetch,
  store: Arc<ScopedSecretStore>,
  granted: Vec<String>,
}

impl SecretFetch {
  pub(crate) fn new(inner: SessionFetch, store: Arc<ScopedSecretStore>, granted: Vec<String>) -> Self {
    Self { inner, store, granted }
  }

  /// Put the values where the handles are.
  fn fill(&self, request: &mut FetchRequest) -> Result<(), String> {
    for name in &self.granted {
      let handle = handle(name);
      if request.headers.iter().all(|(_, value)| !value.contains(&handle)) {
        continue;
      }
      let value = self
        .store
        .value_for(name, &request.url)
        .map_err(|error| error.to_string())?;
      for (_, header) in &mut request.headers {
        *header = header.replace(&handle, value);
      }
      // Whoever answers may not have it sent on to someone else.
      if request.redirect == RedirectMode::Follow {
        request.redirect = RedirectMode::Error;
      }
    }
    Ok(())
  }
}

impl FetchBackend for SecretFetch {
  fn fetch(&self, mut request: FetchRequest) -> FetchFuture<'_> {
    match self.fill(&mut request) {
      Ok(()) => self.inner.fetch(request),
      Err(problem) => Box::pin(std::future::ready(Err(FetchError::Blocked(problem)))),
    }
  }

  fn net_policy(&self, ctx: &Ctx<'_>, realm: Arc<dyn NetPolicy>) -> Arc<dyn NetPolicy> {
    self.inner.net_policy(ctx, realm)
  }
}
