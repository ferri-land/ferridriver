//! How far those who read a page's events are.
//!
//! An answer from the browser resumes its caller at once, while the events
//! that came before it wait in the queue of whoever reads them. A caller that
//! goes on to look at what those events tell of asks for them to be read first.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

#[cfg(feature = "webdriver")]
use futures::future::BoxFuture;
use tokio::sync::{mpsc, oneshot};

#[derive(Clone)]
enum Reader {
  /// A [`Reading`], asked through this.
  Asked(mpsc::UnboundedSender<oneshot::Sender<()>>),
  #[cfg(feature = "webdriver")]
  Barrier(Arc<dyn Fn() -> BoxFuture<'static, ()> + Send + Sync>),
}

impl Reader {
  async fn catch_up(&self) {
    match self {
      Self::Asked(ask) => {
        let (done, read) = oneshot::channel();
        // One that has stopped reading drops it, which ends the wait too.
        let _ = ask.send(done);
        let _ = read.await;
      },
      #[cfg(feature = "webdriver")]
      Self::Barrier(wait) => wait().await,
    }
  }
}

/// All who read the events of a page.
#[derive(Clone, Default)]
pub(crate) struct Readers(Arc<Mutex<Vec<Reader>>>);

impl Readers {
  fn all(&self) -> std::sync::MutexGuard<'_, Vec<Reader>> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// One whose `barrier` ends once it has read what had come before.
  #[cfg(feature = "webdriver")]
  pub(crate) fn add(&self, barrier: impl Fn() -> BoxFuture<'static, ()> + Send + Sync + 'static) {
    self.all().push(Reader::Barrier(Arc::new(barrier)));
  }

  /// Read `events` as one of them.
  pub(crate) fn read<T>(&self, events: mpsc::UnboundedReceiver<T>) -> Reading<T> {
    let (ask, asked) = mpsc::unbounded_channel();
    let mut readers = self.all();
    readers.retain(|reader| !matches!(reader, Reader::Asked(ask) if ask.is_closed()));
    readers.push(Reader::Asked(ask));
    Reading {
      events,
      asked,
      owed: VecDeque::new(),
    }
  }

  /// Wait until each has dealt with all that has come by now. One may pass
  /// what it reads on to another, which has then read it too.
  pub(crate) async fn caught_up(&self) {
    let readers = self.all().clone();
    for _ in 0..readers.len().min(2) {
      futures::future::join_all(readers.iter().map(Reader::catch_up)).await;
    }
  }
}

/// Events, and who wants to know when those there are have been dealt with.
pub(crate) struct Reading<T> {
  events: mpsc::UnboundedReceiver<T>,
  asked: mpsc::UnboundedReceiver<oneshot::Sender<()>>,
  /// Each with how many events there are to read before it is told.
  owed: VecDeque<(usize, oneshot::Sender<()>)>,
}

impl<T> Reading<T> {
  /// The next event. By asking for it, the reader has dealt with the last.
  pub(crate) async fn next(&mut self) -> Option<T> {
    loop {
      while self.owed.front().is_some_and(|(left, _)| *left == 0) {
        if let Some((_, done)) = self.owed.pop_front() {
          let _ = done.send(());
        }
      }
      tokio::select! {
        biased;
        Some(done) = self.asked.recv() => self.owed.push_back((self.events.len(), done)),
        event = self.events.recv() => {
          for (left, _) in &mut self.owed {
            *left = left.saturating_sub(1);
          }
          return event;
        },
      }
    }
  }

  /// Read `events` from now on, and none of what the old ones still had.
  #[cfg(feature = "webkit")]
  pub(crate) fn follow(&mut self, events: mpsc::UnboundedReceiver<T>) {
    for (left, _) in &mut self.owed {
      *left = events.len();
    }
    self.events = events;
  }
}

#[cfg(test)]
mod tests {
  use futures::{FutureExt as _, poll};

  use super::*;

  #[tokio::test]
  async fn a_reader_has_caught_up_once_it_has_dealt_with_what_was_there() {
    let readers = Readers::default();
    assert!(readers.caught_up().now_or_never().is_some(), "nobody reads");
    let (send, events) = mpsc::unbounded_channel();
    let mut reading = readers.read(events);
    for event in [1, 2] {
      send.send(event).unwrap();
    }
    let mut caught_up = Box::pin(readers.caught_up());
    assert!(poll!(&mut caught_up).is_pending());
    assert_eq!(reading.next().await, Some(1));
    send.send(3).unwrap();
    assert_eq!(reading.next().await, Some(2));
    assert!(poll!(&mut caught_up).is_pending(), "the second is still in hand");
    assert_eq!(reading.next().await, Some(3));
    assert!(poll!(&mut caught_up).is_ready());
    drop(reading);
    assert!(readers.caught_up().now_or_never().is_some(), "it has stopped reading");
  }
}
