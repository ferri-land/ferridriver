//! What reading one file may take.

use std::io::Write as _;
use std::time::Duration;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, get_current_pid};

use crate::ReadError;

/// The limits of a process that reads a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
  /// Memory the process may have, in MiB.
  pub memory_mb: u64,
  pub time: Duration,
}

impl Default for Limits {
  fn default() -> Self {
    Self {
      memory_mb: 512,
      time: Duration::from_secs(20),
    }
  }
}

impl Limits {
  pub(crate) fn out_of_time(&self) -> ReadError {
    ReadError::Limit(format!("reading the file took longer than {} s", self.time.as_secs()))
  }

  pub(crate) fn out_of_memory(&self) -> ReadError {
    ReadError::Limit(format!(
      "reading the file needs more than {} MiB of memory",
      self.memory_mb
    ))
  }
}

/// Holds this process to `limits` from now on: it ends the moment it goes
/// over one. For a process that does nothing but read a file.
///
/// # Errors
///
/// Fails when the system refuses a limit or a thread.
pub fn confine(limits: Limits) -> Result<(), ReadError> {
  let system = System::new().map_err(std::io::Error::other)?;
  let own = get_current_pid().map_err(std::io::Error::other)?;
  std::thread::Builder::new()
    .name("limits".to_owned())
    .spawn(move || watch(limits, system, own))?;
  #[cfg(unix)]
  limit(rustix::process::Resource::Core, 0)?;
  // Holds even when the thread that watches gets no turn. Measured from here,
  // since an allocator takes room it does not use as the program starts.
  #[cfg(target_os = "linux")]
  limit(
    rustix::process::Resource::Data,
    allocated()?.saturating_add(limits.memory_mb << 20),
  )?;
  Ok(())
}

#[cfg(unix)]
fn limit(resource: rustix::process::Resource, most: u64) -> Result<(), ReadError> {
  let limit = rustix::process::Rlimit {
    current: Some(most),
    maximum: Some(most),
  };
  rustix::process::setrlimit(resource, limit).map_err(std::io::Error::from)?;
  Ok(())
}

/// Bytes this process may write to without asking for more.
#[cfg(target_os = "linux")]
fn allocated() -> std::io::Result<u64> {
  let status = std::fs::read_to_string("/proc/self/status")?;
  let kib = status
    .lines()
    .find_map(|line| line.strip_prefix("VmData:"))
    .and_then(|line| line.split_whitespace().next())
    .and_then(|kib| kib.parse::<u64>().ok())
    .ok_or_else(|| std::io::Error::other("the system does not say what memory the process has"))?;
  Ok(kib << 10)
}

fn watch(limits: Limits, mut system: System, own: Pid) {
  let started = std::time::Instant::now();
  while started.elapsed() < limits.time {
    let memory = ProcessRefreshKind::nothing().with_memory();
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[own]), false, memory);
    if system
      .process(own)
      .is_some_and(|own| own.memory() > limits.memory_mb << 20)
    {
      return stop(&limits.out_of_memory());
    }
    std::thread::sleep(Duration::from_millis(5));
  }
  stop(&limits.out_of_time());
}

fn stop(why: &ReadError) {
  let _ = writeln!(std::io::stderr(), "{why}");
  std::process::abort();
}
