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
  /// is, as no site can have one resolve elsewhere. None is no browser's request.
  #[must_use]
  pub fn knows_host(&self, host: Option<&str>) -> bool {
    let Some(host) = host else { return true };
    let name = without_port(host);
    name.parse::<std::net::Ipv4Addr>().is_ok()
      || is_bracketed_address(name)
      || name.eq_ignore_ascii_case("localhost")
      || (self.hosts.iter()).any(|known| known.eq_ignore_ascii_case(host) || known.eq_ignore_ascii_case(name))
  }

  /// Whether a request with this `Origin` may be answered. Programs send none.
  #[must_use]
  pub fn lets_in(&self, origin: Option<&str>) -> bool {
    origin.is_none_or(|origin| self.origins.iter().any(|known| known.eq_ignore_ascii_case(origin)))
  }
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

fn is_bracketed_address(name: &str) -> bool {
  let inner = name.strip_prefix('[').and_then(|name| name.strip_suffix(']'));
  inner.is_some_and(|inner| inner.parse::<std::net::Ipv6Addr>().is_ok())
}

#[cfg(test)]
mod tests {
  use super::Callers;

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
    ] {
      assert!(callers.knows_host(Some(known)), "{known}");
    }
    assert!(callers.knows_host(None));
    for other in [
      "evil.example",
      "evil.example:9222",
      "127.0.0.1.evil.example",
      "localhost.evil.example",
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
