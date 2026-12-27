//! Whose records and state machines the `world` and `machine` of ferrimock are
//! in a realm.

use ferridriver::context::BrowserContext;
use ferridriver::mock::MockState;
use ferrijs::js::Ctx;
use std::sync::Arc;

/// What the global `world` and `machine` of a realm work on.
struct RealmState {
  state: MockState,
  /// The context whose state it is. There is none while no context has come
  /// into the realm.
  owner: Option<BrowserContext>,
}

fn bind(ctx: &Ctx<'_>, state: &MockState) {
  ferrimock::scripting::bind_world(ctx, Arc::clone(state.world()));
  ferrimock::scripting::bind_machines(ctx, Arc::clone(state.machines()));
}

/// Give a new realm a state. What a script puts there before it has a context
/// is what its first context starts with.
pub(crate) fn install(ctx: &Ctx<'_>) {
  let state = MockState::new();
  bind(ctx, &state);
  ferrijs::host::set(ctx, RealmState { state, owner: None });
}

/// A context has come into the realm. The globals are those of the first one,
/// until it is closed: a worker runs one test after another in one realm, and
/// each has a context of its own.
pub(crate) fn context_seen(ctx: &Ctx<'_>, context: &BrowserContext) {
  let state = ferrijs::host::with(ctx, |realm: &mut RealmState| {
    match &realm.owner {
      Some(owner) if !owner.is_closed() => return None,
      Some(_) => realm.state = context.mock_state(),
      None => realm.state = context.adopt_mock_state(realm.state.clone()),
    }
    realm.owner = Some(context.clone());
    Some(realm.state.clone())
  });
  if let Some(state) = state.flatten() {
    bind(ctx, &state);
  }
}

/// Undo that filling a registry binds `machine` to it, whichever context it is
/// for.
pub(super) fn restore(ctx: &Ctx<'_>) {
  if let Some(state) = ferrijs::host::with(ctx, |realm: &mut RealmState| realm.state.clone()) {
    bind(ctx, &state);
  }
}
