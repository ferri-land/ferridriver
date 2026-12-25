//! The mock routes mounted in each context.

use std::sync::Arc;

use ferridriver::context::BrowserContext;
use ferridriver::mock::MockRouter;
use ferrijs::js::{Ctx, Value};

use super::MockRouteHandleJs;
use crate::bindings::convert::{FerriResultCtxExt, json_to_js, throw_named};

struct MountedMock {
  id: u64,
  context: Option<BrowserContext>,
  router: Arc<MockRouter>,
  disposable: Arc<ferridriver::Disposable>,
}

impl MountedMock {
  fn is_in(&self, context: &BrowserContext) -> bool {
    self.context.as_ref().is_none_or(|own| own.is_same_context(context))
  }
}

#[derive(Default)]
struct ActiveMockRoutes {
  next_id: u64,
  mounted: Vec<MountedMock>,
}

/// Per-realm registry of active `MockRouter`s mounted via `context.routeMock`
/// or `page.routeMock`, backing `context.activeMocks()` and
/// `await context.clearMocks()`.
fn with_mock_routes<R>(ctx: &Ctx<'_>, f: impl FnOnce(&mut ActiveMockRoutes) -> R) -> R {
  ferrijs::host::with_or_default(ctx, f)
}

/// Track a newly mounted `(router, disposable)` pair in the realm's active mock
/// registry and return its [`MockRouteHandleJs`].
pub(crate) fn register_mounted_mock(
  ctx: &Ctx<'_>,
  context: Option<BrowserContext>,
  router: Arc<MockRouter>,
  disposable: ferridriver::Disposable,
) -> MockRouteHandleJs {
  let disposable = Arc::new(disposable);
  let id = with_mock_routes(ctx, |state| {
    state
      .mounted
      .retain(|entry| entry.context.as_ref().is_none_or(|context| !context.is_closed()));
    state.next_id = state.next_id.saturating_add(1);
    let id = state.next_id;
    state.mounted.push(MountedMock {
      id,
      context,
      router: Arc::clone(&router),
      disposable: Arc::clone(&disposable),
    });
    id
  });
  MockRouteHandleJs { id, router, disposable }
}

pub(super) fn unregister_mounted_mock(ctx: &Ctx<'_>, id: u64) {
  if id == 0 {
    return;
  }
  with_mock_routes(ctx, |state| state.mounted.retain(|entry| entry.id != id));
}

/// Snapshot all active mock routers mounted in `context` for
/// `context.activeMocks()`: returns an array of `{ mockCount, stats, coverage }`.
pub(crate) fn active_mocks_js<'js>(ctx: &Ctx<'js>, context: &BrowserContext) -> ferrijs::js::Result<Value<'js>> {
  let routers: Vec<Arc<MockRouter>> = with_mock_routes(ctx, |state| {
    state
      .mounted
      .iter()
      .filter(|entry| entry.is_in(context))
      .map(|entry| Arc::clone(&entry.router))
      .collect()
  });
  let items: Vec<serde_json::Value> = routers
    .iter()
    .map(|router| {
      Ok(serde_json::json!({
        "mockCount": router.mock_count(),
        "stats": serde_json::to_value(router.stats())
          .map_err(|e| throw_named(ctx, "Error", format!("serialize mock stats: {e}")))?,
        "coverage": serde_json::to_value(router.coverage())
          .map_err(|e| throw_named(ctx, "Error", format!("serialize mock coverage: {e}")))?,
      }))
    })
    .collect::<ferrijs::js::Result<Vec<_>>>()?;
  json_to_js(ctx, &serde_json::Value::Array(items))
}

/// Dispose every active mock router mounted in `context` and clear any
/// pending `ferrimock` JS handler registrations, returning the count disposed.
pub(crate) async fn clear_mocks_js(ctx: &Ctx<'_>, context: &BrowserContext) -> ferrijs::js::Result<usize> {
  let mounted: Vec<MountedMock> = with_mock_routes(ctx, |state| {
    state.mounted.extract_if(.., |entry| entry.is_in(context)).collect()
  });
  ferrimock::scripting::clear_registered_mocks(ctx).map_err(|e| {
    throw_named(
      ctx,
      "Error",
      format!("failed to clear registered ferrimock handlers: {e}"),
    )
  })?;
  let count = mounted.len();
  let mut first_err = None;
  for entry in mounted {
    if let Err(err) = entry.disposable.dispose().await
      && first_err.is_none()
    {
      first_err = Some(err);
    }
  }
  if let Some(err) = first_err {
    return Err(err).into_js_with(ctx);
  }
  Ok(count)
}
