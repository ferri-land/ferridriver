//! Time the process spends parked at the debugger, and deadlines that do
//! not run while it is.
//!
//! `test --debug` holds a run in front of an API call for as long as a
//! person is reading the page, and every deadline that would otherwise fire
//! meanwhile has to stand still: the test's own timeout, the script engine's
//! per-call timeout, an operation's budget. The clock is the one that the test
//! runner reads.

use std::borrow::Borrow;
use std::future::Future;
use std::time::Duration;

pub use ferrijs_expect::pause::{ParkGuard, Timedout, is_parked, park, parked, run_within};

/// When an operation is to have ended.
#[derive(Debug, Clone, Copy)]
pub struct Deadline {
  at: Option<tokio::time::Instant>,
  /// `None` where it runs while the process is parked as well.
  parked_before: Option<Duration>,
}

impl Deadline {
  /// One that stands still while the process is parked.
  #[must_use]
  pub fn suspended_by_parks(at: Option<tokio::time::Instant>) -> Self {
    Self {
      at,
      parked_before: Some(parked()),
    }
  }

  #[must_use]
  pub fn wall_clock(at: Option<tokio::time::Instant>) -> Self {
    Self {
      at,
      parked_before: None,
    }
  }

  #[must_use]
  pub fn effective(&self) -> Option<tokio::time::Instant> {
    self.at.map(|at| {
      self
        .parked_before
        .and_then(|before| at.checked_add(parked().saturating_sub(before)))
        .unwrap_or(at)
    })
  }
}

pin_project_lite::pin_project! {
  pub struct DeadlineFuture<F, D> {
    #[pin]
    future: F,
    timer: Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
    deadline: D,
  }
}

pub fn with_deadline<F: Future, D: Borrow<Deadline>>(deadline: D, future: F) -> DeadlineFuture<F, D> {
  DeadlineFuture {
    future,
    timer: None,
    deadline,
  }
}

impl<F: Future, D: Borrow<Deadline>> Future for DeadlineFuture<F, D> {
  type Output = Result<F::Output, Timedout>;

  fn poll(self: std::pin::Pin<&mut Self>, context: &mut std::task::Context<'_>) -> std::task::Poll<Self::Output> {
    use std::task::Poll;
    const PARK_TICK: Duration = Duration::from_millis(100);
    let mut this = self.project();
    let deadline: &Deadline = (*this.deadline).borrow();
    if deadline
      .effective()
      .is_some_and(|deadline| tokio::time::Instant::now() >= deadline)
    {
      return Poll::Ready(Err(Timedout));
    }
    // The future can release the debugger park itself, so it must remain polled while parked.
    if let Poll::Ready(output) = this.future.as_mut().poll(context) {
      return Poll::Ready(Ok(output));
    }
    let Some(at) = deadline.effective() else {
      return Poll::Pending;
    };
    let wake = if deadline.parked_before.is_some() && is_parked() {
      tokio::time::Instant::now() + PARK_TICK
    } else {
      at
    };
    let timer = this
      .timer
      .get_or_insert_with(|| Box::pin(tokio::time::sleep_until(wake)));
    if timer.deadline() != wake {
      timer.as_mut().reset(wake);
    }
    if timer.as_mut().poll(context).is_ready() {
      if deadline
        .effective()
        .is_some_and(|deadline| tokio::time::Instant::now() >= deadline)
      {
        return Poll::Ready(Err(Timedout));
      }
      context.waker().wake_by_ref();
    }
    Poll::Pending
  }
}
