//! What a script may reach: the policy of its realm, which is ferrijs's. Every `fetch`
//! and every `request` answers to it, on the first URL and on every redirect. There is
//! no second policy above it: what has to be held to less, such as an extension, has a
//! realm of its own.

use std::sync::{Arc, Mutex};

use ferridriver::http_client::{HttpClient, NetGuard, NetPolicy};
use ferrijs::fetch::{FetchBackend, FetchFuture, FetchRequest};
use ferrijs::js::Ctx;

/// Match a host against one allow-list entry set: exact, or a
/// leading-wildcard suffix (`*.acme.com` also matches the bare apex
/// `acme.com`). The runtime's `NetRule`, which checks each request, reads the
/// same syntax.
#[must_use]
pub fn host_allowed(host: &str, net: &[String]) -> bool {
  net.iter().any(|p| {
    if p == host {
      return true;
    }
    if let Some(suffix) = p.strip_prefix("*.") {
      return host == suffix || host.ends_with(&format!(".{suffix}"));
    }
    false
  })
}

/// The engine guard for a request: `policy`, the cloud-metadata endpoints blocked for
/// every script request regardless of grant (closes the default-open
/// SSRF), loopback left reachable so local test servers keep working.
pub(crate) fn guard(policy: Option<Arc<dyn NetPolicy>>) -> NetGuard {
  NetGuard {
    policy,
    block_metadata: true,
    block_private: false,
  }
}

/// The realm's own policy, for a binding building a guard.
pub(crate) fn realm_policy(ctx: &Ctx<'_>) -> Option<Arc<dyn NetPolicy>> {
  ferrijs::access::container(ctx).map(|c| c as Arc<dyn NetPolicy>)
}

/// `fetch` over the session's HTTP context: the same core the
/// Playwright-style `request` binding wraps, so one net policy applies
/// to both. The client is swapped per call, because a run can carry a
/// context-bound client where the one before it had none.
pub struct SessionFetch {
  client: Mutex<Arc<HttpClient>>,
}

impl SessionFetch {
  #[must_use]
  pub fn new(client: Arc<HttpClient>) -> Self {
    Self {
      client: Mutex::new(client),
    }
  }

  pub fn set_client(&self, client: Arc<HttpClient>) {
    *self.client.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = client;
  }

  pub(crate) fn client(&self) -> Arc<HttpClient> {
    Arc::clone(&self.client.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
  }
}

impl FetchBackend for SessionFetch {
  fn fetch(&self, request: FetchRequest) -> FetchFuture<'_> {
    let client = self.client();
    Box::pin(async move {
      client
        .send_whatwg(ferridriver::http_client::WhatwgRequest {
          url: request.url,
          method: request.method,
          headers: request.headers,
          body: request.body,
          redirect: request.redirect,
          credentials: request.credentials,
          net_guard: request.net_guard,
          timeout: request.timeout,
        })
        .await
    })
  }

  fn net_policy(&self, _ctx: &Ctx<'_>, realm: Arc<dyn NetPolicy>) -> Arc<dyn NetPolicy> {
    realm
  }
}

/// Whether everything `entry` allows is within `ceiling`: a host that it allows, or
/// a wildcard inside one of its wildcards. No single host covers a wildcard.
#[must_use]
pub fn net_entry_subsumed(entry: &str, ceiling: &[String]) -> bool {
  if let Some(suffix) = entry.strip_prefix("*.") {
    ceiling.iter().any(|allowed| {
      let wider = allowed.strip_prefix("*.");
      wider.is_some_and(|wider| suffix == wider || suffix.ends_with(&format!(".{wider}")))
    })
  } else {
    host_allowed(entry, ceiling)
  }
}

#[cfg(test)]
mod tests {
  use super::net_entry_subsumed;

  fn list(entries: &[&str]) -> Vec<String> {
    entries.iter().map(|entry| (*entry).to_owned()).collect()
  }

  #[test]
  fn an_entry_is_covered_by_one_that_is_as_wide() {
    let ceiling = list(&["*.acme.com", "localhost"]);
    for entry in ["localhost", "acme.com", "api.acme.com", "*.acme.com", "*.eu.acme.com"] {
      assert!(net_entry_subsumed(entry, &ceiling), "{entry}");
    }
    for entry in ["*.localhost", "*.com", "evilacme.com", "*.evilacme.com", "example.com"] {
      assert!(!net_entry_subsumed(entry, &ceiling), "{entry}");
    }
  }
}
