//! What the worker keeps between jobs: browsers, test workers, compiled specs and bytecode.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use ferridriver::pool::{BrowserPoolConfig, WarmBrowserPool};
use ferridriver_config::FerridriverConfig;
use ferridriver_script::{BytecodeCacheConfig, ScriptBytecodeCache, default_runtime_tag};
use ferridriver_test::config::CliOverrides;
use ferridriver_test::dispatcher::TestAssignment;
use ferridriver_test::{TestFailure, TestRunner, WarmRun, WarmWorker};
use rustc_hash::FxHashMap;
use tokio::sync::Notify;

use super::wire::StatsPayload;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct WarmWorkerKey {
  pub(super) slot: usize,
  pub(super) browser: &'static str,
  pub(super) headless: bool,
}

/// A spec and what of a job its plan is made with.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct SpecPlanKey {
  pub(super) spec: PathBuf,
  pub(super) work_dir: PathBuf,
  pub(super) browser: &'static str,
  pub(super) headless: bool,
}

pub(super) struct CachedSpecPlan {
  /// The variables of the job it was made for, which its VMs run with.
  pub(super) env: std::collections::BTreeMap<String, String>,
  pub(super) plan: ferridriver_test::model::TestPlan,
  pub(super) session_pool: Arc<ferridriver_script::test_files::SessionPool>,
}

/// The test worker of a slot, which another takes the place of once it is not fit for the next
/// test. Its browser starts with the first test that needs one.
pub(super) struct SlotWorker {
  slot: u32,
  config: ferridriver_test::config::TestConfig,
  /// `None` once it is closed.
  worker: Option<WarmWorker>,
  dispatched: u64,
}

impl SlotWorker {
  pub(super) fn new(slot: usize, config: ferridriver_test::config::TestConfig) -> Result<Self, TestFailure> {
    let slot = u32::try_from(slot).unwrap_or(u32::MAX);
    let worker = start(slot, &config)?;
    Ok(Self {
      slot,
      config,
      worker: Some(worker),
      dispatched: 0,
    })
  }

  /// Run the tests from here on under `config`. Its browser and suites stay as they are.
  ///
  /// # Errors
  ///
  /// Returns what is wrong with it. The one there was stays.
  pub(super) fn set_config(&mut self, config: ferridriver_test::config::TestConfig) -> Result<(), TestFailure> {
    if let Some(worker) = &mut self.worker {
      let runner = TestRunner::new(config.clone(), CliOverrides::default());
      worker.set_config(&Arc::new(runner.config().clone()))?;
    }
    self.config = config;
    Ok(())
  }

  /// # Errors
  ///
  /// Returns why a new worker does not start, where the last one was closed.
  pub(super) async fn run_test(&mut self, test: &TestAssignment) -> Result<WarmRun, TestFailure> {
    let worker = match &mut self.worker {
      Some(worker) => worker,
      closed => closed.insert(start(self.slot, &self.config)?),
    };
    self.dispatched = self.dispatched.saturating_add(1);
    Ok(Box::pin(worker.run_test(test)).await)
  }

  /// Run the `afterAll` hooks of a suite. Answers what failed.
  pub(super) async fn finish_suite(&mut self, key: &str) -> Vec<String> {
    match &mut self.worker {
      Some(worker) => Box::pin(worker.finish_scope(key)).await,
      None => Vec::new(),
    }
  }

  /// Close the worker, so that the next test gets a new one with a new browser. Answers what
  /// failed.
  pub(super) async fn renew(&mut self) -> Vec<String> {
    match self.worker.take() {
      Some(worker) => Box::pin(worker.shut_down()).await,
      None => Vec::new(),
    }
  }

  pub(super) fn dispatched(&self) -> u64 {
    self.dispatched
  }

  pub(super) fn active_suites(&self) -> usize {
    self.worker.as_ref().map_or(0, WarmWorker::active_scopes)
  }
}

fn start(slot: u32, config: &ferridriver_test::config::TestConfig) -> Result<WarmWorker, TestFailure> {
  let runner = TestRunner::new(config.clone(), CliOverrides::default());
  let ahead = usize::try_from(config.contexts_ahead()).unwrap_or_default();
  let settled = Arc::new(runner.config().clone());
  let host = Arc::clone(runner.host()) as Arc<dyn ferridriver_test::host::TestHost>;
  let fixtures = ferridriver_test::collect_rust_fixtures();
  let worker = WarmWorker::new(slot, &settled, fixtures, Some(host), None, None)?;
  Ok(worker.with_expected_tests(ahead))
}

pub(super) struct WorkerState {
  pub(super) config: FerridriverConfig,
  pub(super) pool: WarmBrowserPool,
  pub(super) warm_workers: tokio::sync::Mutex<FxHashMap<WarmWorkerKey, Arc<tokio::sync::Mutex<SlotWorker>>>>,
  pub(super) spec_plans: tokio::sync::Mutex<FxHashMap<SpecPlanKey, CachedSpecPlan>>,
  pub(super) bytecode_cache: ScriptBytecodeCache,
  pub(super) runtime_tag: String,
  started_at: Instant,
  draining: AtomicBool,
  in_flight: AtomicUsize,
  drained: Notify,
  pub(super) shutdown: Notify,
}

impl WorkerState {
  pub(super) fn new(config: FerridriverConfig, pool_config: BrowserPoolConfig) -> Arc<Self> {
    Arc::new(Self {
      config,
      pool: WarmBrowserPool::new(pool_config),
      warm_workers: tokio::sync::Mutex::new(FxHashMap::default()),
      spec_plans: tokio::sync::Mutex::new(FxHashMap::default()),
      bytecode_cache: ScriptBytecodeCache::new(BytecodeCacheConfig::default()),
      runtime_tag: default_runtime_tag(),
      started_at: Instant::now(),
      draining: AtomicBool::new(false),
      in_flight: AtomicUsize::new(0),
      drained: Notify::new(),
      shutdown: Notify::new(),
    })
  }

  pub(super) async fn shutdown_warm_workers(&self) {
    let workers: Vec<Arc<tokio::sync::Mutex<SlotWorker>>> = {
      let mut guard = self.warm_workers.lock().await;
      guard.drain().map(|(_, w)| w).collect()
    };
    for worker in workers {
      for error in worker.lock().await.renew().await {
        tracing::warn!(target: "ferridriver::worker", error, "warm test worker shutdown error");
      }
    }

    let pools: Vec<Arc<ferridriver_script::test_files::SessionPool>> = {
      let mut guard = self.spec_plans.lock().await;
      guard.drain().map(|(_, cached)| cached.session_pool).collect()
    };
    for session_pool in pools {
      session_pool.teardown().await;
    }
  }

  fn uptime_ms(&self) -> u64 {
    u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX)
  }

  pub(super) fn is_draining(&self) -> bool {
    self.draining.load(Ordering::Acquire)
  }

  pub(super) fn begin_shutdown(&self) {
    self.draining.store(true, Ordering::Release);
    self.shutdown.notify_waiters();
  }

  pub(super) async fn wait_for_drain(&self) {
    loop {
      let notified = self.drained.notified();
      if self.in_flight.load(Ordering::Acquire) == 0 {
        return;
      }
      notified.await;
    }
  }

  pub(super) fn stats_payload(&self) -> StatsPayload {
    let pool_stats = self.pool.stats();
    let cache_stats = self.bytecode_cache.stats();
    StatsPayload {
      browsers: pool_stats.browsers,
      total_runs: pool_stats.total_runs,
      cache_hits: cache_stats.hits,
      cache_misses: cache_stats.misses,
      cache_evictions: cache_stats.evictions,
      cache_entries: cache_stats.entries,
      cache_bytes: cache_stats.bytes,
      uptime_ms: self.uptime_ms(),
    }
  }
}

pub(super) struct InFlightGuard {
  state: Arc<WorkerState>,
}

impl InFlightGuard {
  pub(super) fn acquire(state: &Arc<WorkerState>) -> Self {
    state.in_flight.fetch_add(1, Ordering::AcqRel);
    Self {
      state: Arc::clone(state),
    }
  }
}

impl Drop for InFlightGuard {
  fn drop(&mut self) {
    if self.state.in_flight.fetch_sub(1, Ordering::AcqRel) == 1 {
      self.state.drained.notify_waiters();
    }
  }
}

pub(super) fn spawn_idle_reaper(state: Arc<WorkerState>, idle_timeout: Duration) -> tokio::task::JoinHandle<()> {
  tokio::spawn(async move {
    if idle_timeout.is_zero() {
      return;
    }
    let interval = (idle_timeout / 2).clamp(Duration::from_secs(5), Duration::from_secs(30));
    let mut ticker = tokio::time::interval(interval);
    ticker.tick().await;
    loop {
      tokio::select! {
        _ = ticker.tick() => {
          let reaped = state.pool.reap_expired().await;
          if reaped > 0 {
            tracing::debug!(target: "ferridriver::worker", reaped, "reaped expired warm browsers");
          }
        }
        () = state.shutdown.notified() => break,
      }
    }
  })
}
