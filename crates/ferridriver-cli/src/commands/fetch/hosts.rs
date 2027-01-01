//! How often one host is asked, and whether it wants to be.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ferridriver::http_client::HttpClient;
use reqwest::Url;
use rustc_hash::FxHashMap;
use tokio::sync::{OnceCell, OwnedMutexGuard, OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

use super::robots::Robots;

const ROBOTS_TIMEOUT_MS: u64 = 10_000;

pub(super) struct Hosts {
  client: HttpClient,
  per_host: usize,
  delay: Duration,
  ignore_robots: bool,
  /// By origin.
  known: Mutex<FxHashMap<String, Arc<Host>>>,
}

struct Host {
  at_once: Arc<Semaphore>,
  /// When the next page may be asked for. Whoever holds it is that page.
  next: Arc<tokio::sync::Mutex<Instant>>,
  robots: OnceCell<Robots>,
}

/// A page's turn at its host, which ends when this is dropped.
#[derive(Default)]
pub(super) struct Turn {
  _permit: Option<OwnedSemaphorePermit>,
  next: Option<OwnedMutexGuard<Instant>>,
  delay: Duration,
}

impl Turn {
  /// The page is asked for now, and the next may be once the delay is over.
  pub(super) fn begin(&mut self) {
    if let Some(mut next) = self.next.take() {
      *next = Instant::now() + self.delay;
    }
  }
}

/// Why a page is not read at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Forbidden;

impl Hosts {
  pub(super) fn new(client: HttpClient, per_host: usize, delay: Duration, ignore_robots: bool) -> Self {
    Self {
      client,
      per_host: per_host.max(1),
      delay,
      ignore_robots,
      known: Mutex::default(),
    }
  }

  fn host(&self, url: &Url) -> Arc<Host> {
    let mut hosts = self.known.lock().unwrap_or_else(PoisonError::into_inner);
    let host = hosts.entry(url.origin().ascii_serialization()).or_insert_with(|| {
      Arc::new(Host {
        at_once: Arc::new(Semaphore::new(self.per_host)),
        next: Arc::new(tokio::sync::Mutex::new(Instant::now())),
        robots: OnceCell::new(),
      })
    });
    Arc::clone(host)
  }

  /// Wait until the host may be asked for `url`.
  pub(super) async fn turn(&self, url: &Url) -> Result<Turn, Forbidden> {
    if !matches!(url.scheme(), "http" | "https") {
      return Ok(Turn::default());
    }
    let host = self.host(url);
    let permit = Arc::clone(&host.at_once).acquire_owned().await.ok();
    let mut delay = self.delay;
    if !self.ignore_robots {
      let robots = host.robots.get_or_init(|| self.robots(url)).await;
      let path = match url.query() {
        Some(query) => format!("{}?{query}", url.path()),
        None => url.path().to_owned(),
      };
      if !robots.allows(&path) {
        return Err(Forbidden);
      }
      delay = delay.max(robots.crawl_delay.unwrap_or_default());
    }
    let next = Arc::clone(&host.next).lock_owned().await;
    tokio::time::sleep_until(*next).await;
    Ok(Turn {
      _permit: permit,
      // Without a delay there is nothing for the next to wait for, and this
      // one may have a tab to open first.
      next: (!delay.is_zero()).then_some(next),
      delay,
    })
  }

  /// Hold every page of the host back, as it asked with a 429 or a 503.
  pub(super) async fn hold(&self, url: &Url, wait: Duration) {
    let host = self.host(url);
    let mut next = host.next.lock().await;
    *next = (*next).max(Instant::now() + wait);
  }

  async fn robots(&self, url: &Url) -> Robots {
    let Ok(at) = url.join("/robots.txt") else {
      return Robots::default();
    };
    let answer = self
      .client
      .get(at.as_str())
      .timeout(ROBOTS_TIMEOUT_MS)
      .fail_on_status_code(false)
      .await;
    match answer {
      Ok(answer) if (200..300).contains(&answer.status()) => answer
        .text()
        .map_or_else(|_| Robots::default(), |text| Robots::parse(&text)),
      Ok(answer) if answer.status() >= 500 => Robots::nothing_allowed(),
      // It has none, or cannot be reached, which reading the page will tell.
      Ok(_) | Err(_) => Robots::default(),
    }
  }
}
