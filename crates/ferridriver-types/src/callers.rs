//! Who may use a server on this machine: programs, and not every page that a browser here shows.
//!
//! A page of any site can open a WebSocket to a loopback port, and send it requests. The browser
//! says so in `Origin`. A site can also have its own name resolve to 127.0.0.1, which makes the
//! server a part of that site for the browser. Then only `Host` tells, with a name nobody here
//! gave the server.

/// What a server lets in beside programs that call it by address.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Callers {
  hosts: Vec<String>,
  origins: Vec<String>,
}

impl Callers {
  /// `hosts` are names the server has beside its address and `localhost`, with a port or for any.
  /// `origins` are those whose pages may call it, as `https://app.example.com`.
  #[must_use]
  pub fn new(hosts: impl IntoIterator<Item = String>, origins: impl IntoIterator<Item = String>) -> Self {
    let trimmed = |given: String| given.trim().trim_end_matches('/').to_owned();
    let given = |of: Vec<String>| of.into_iter().filter(|one| !one.is_empty()).collect();
    Self {
      hosts: given(hosts.into_iter().map(trimmed).collect()),
      origins: given(origins.into_iter().map(trimmed).collect()),
    }
  }

  /// Whether a request for `host`, the header of that name, is meant for this server. An address
  /// is, as no site can have one resolve elsewhere, and so is `localhost` with every name below
  /// it, which nobody can register. None is no browser's request.
  #[must_use]
  pub fn knows_host(&self, host: Option<&str>) -> bool {
    let Some(host) = host else { return true };
    let name = without_port(host);
    name.parse::<std::net::Ipv4Addr>().is_ok()
      || bracketed_address(name).is_some()
      || is_localhost(name)
      || (self.hosts.iter()).any(|known| known.eq_ignore_ascii_case(host) || known.eq_ignore_ascii_case(name))
  }

  /// Whether a request with this `Origin` may be answered. Programs send none.
  #[must_use]
  pub fn lets_in(&self, origin: Option<&str>) -> bool {
    origin.is_none_or(|origin| self.origins.iter().any(|known| known.eq_ignore_ascii_case(origin)))
  }
}

/// Whether a page of this `Origin` is served by the machine itself, over loopback.
#[must_use]
pub fn is_local_origin(origin: &str) -> bool {
  let host = origin
    .strip_prefix("http://")
    .or_else(|| origin.strip_prefix("https://"));
  host.map(without_port).is_some_and(|name| {
    is_localhost(name)
      || (name.parse::<std::net::Ipv4Addr>()).is_ok_and(|address| address.is_loopback())
      || bracketed_address(name).is_some_and(|address| address.is_loopback())
  })
}

fn is_localhost(name: &str) -> bool {
  let name = name.to_ascii_lowercase();
  name
    .strip_suffix("localhost")
    .is_some_and(|below| below.is_empty() || below.ends_with('.'))
}

fn without_port(host: &str) -> &str {
  match host.rsplit_once(':') {
    Some((name, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) && !is_open(name) => name,
    _ => host,
  }
}

/// Whether the last colon was one of an address rather than before a port.
fn is_open(name: &str) -> bool {
  name.starts_with('[') && !name.ends_with(']')
}

fn bracketed_address(name: &str) -> Option<std::net::Ipv6Addr> {
  name.strip_prefix('[')?.strip_suffix(']')?.parse().ok()
}

#[cfg(test)]
mod tests {
  use super::{Callers, is_local_origin};

  #[test]
  fn an_address_and_localhost_are_known_and_any_other_name_is_not() {
    let callers = Callers::default();
    for known in [
      "127.0.0.1",
      "127.0.0.1:9222",
      "10.1.2.3:1",
      "[::1]",
      "[::1]:80",
      "localhost",
      "LocalHost:3",
      "app.localhost:3",
    ] {
      assert!(callers.knows_host(Some(known)), "{known}");
    }
    assert!(callers.knows_host(None));
    for other in [
      "evil.example",
      "evil.example:9222",
      "127.0.0.1.evil.example",
      "localhost.evil.example",
      "evillocalhost",
      "localhost:evil",
      "[::1].evil.example",
      "",
    ] {
      assert!(!callers.knows_host(Some(other)), "{other}");
    }
  }

  #[test]
  fn a_name_is_known_for_its_port_or_for_any() {
    let callers = Callers::new(["grid.example.com".to_owned(), "one.example.com:80".to_owned()], []);
    assert!(callers.knows_host(Some("Grid.example.com:4444")));
    assert!(callers.knows_host(Some("one.example.com:80")));
    assert!(!callers.knows_host(Some("one.example.com:81")));
    assert!(!callers.knows_host(Some("a.grid.example.com")));
  }

  #[test]
  fn an_origin_is_local_on_loopback_only() {
    for local in [
      "http://localhost:9323",
      "https://127.0.0.1",
      "http://app.localhost",
      "http://[::1]:1",
    ] {
      assert!(is_local_origin(local), "{local}");
    }
    for other in [
      "https://evil.example",
      "http://127.0.0.1.evil.example",
      "http://10.1.2.3",
      "null",
      "file://",
    ] {
      assert!(!is_local_origin(other), "{other}");
    }
  }

  #[test]
  fn only_pages_that_were_named_are_let_in() {
    let callers = Callers::new([], ["https://app.example.com/".to_owned()]);
    assert!(callers.lets_in(None));
    assert!(callers.lets_in(Some("https://app.example.com")));
    for other in [
      "https://evil.example",
      "null",
      "http://app.example.com",
      "http://localhost:3000",
      "",
    ] {
      assert!(!callers.lets_in(Some(other)), "{other}");
    }
  }
}
