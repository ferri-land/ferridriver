//! What a host has every context of the process ask, beside what each was made with.
//!
//! A run of tests or a script makes contexts wherever its code does, so there is no
//! one set of options to put a gate in. A context cannot opt out of what is set here.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use crate::action_gate::{ActionGate, CompositeActionGate};
use crate::heal::HealHook;

static GATE: RwLock<Option<Arc<dyn ActionGate>>> = RwLock::new(None);
static HEALER: RwLock<Option<Arc<dyn HealHook>>> = RwLock::new(None);
/// So that an action without a healer pays one load for asking.
static HEALS: AtomicBool = AtomicBool::new(false);

/// Ask `gate` too before anything with consequences happens, in every page opened
/// from now on. None takes it away again.
pub fn set_action_gate(gate: Option<Arc<dyn ActionGate>>) {
  *GATE.write().unwrap_or_else(PoisonError::into_inner) = gate;
}

/// Ask `healer` when an action finds no element and its page has none of its own.
pub fn set_heal_hook(healer: Option<Arc<dyn HealHook>>) {
  HEALS.store(healer.is_some(), Ordering::Release);
  *HEALER.write().unwrap_or_else(PoisonError::into_inner) = healer;
}

/// `own` and the one asked everywhere: both have to allow.
pub(crate) fn gate_with(own: Option<Arc<dyn ActionGate>>) -> Option<Arc<dyn ActionGate>> {
  let everywhere = GATE.read().unwrap_or_else(PoisonError::into_inner).clone();
  match (own, everywhere) {
    (Some(own), Some(everywhere)) => Some(Arc::new(CompositeActionGate::new(own, everywhere))),
    (own, everywhere) => own.or(everywhere),
  }
}

pub(crate) fn heals() -> bool {
  HEALS.load(Ordering::Acquire)
}

pub(crate) fn healer() -> Option<Arc<dyn HealHook>> {
  HEALER.read().unwrap_or_else(PoisonError::into_inner).clone()
}
