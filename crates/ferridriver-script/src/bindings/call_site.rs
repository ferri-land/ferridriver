//! Where in the user's source an API call was written.
//!
//! Core opens an action span several awaits after the JS call that asked
//! for it: an `async fn` binding body first runs when the VM executor
//! polls it, by which time the caller's JS frame is gone. So the position
//! has to be taken at the boundary, while the stack is still live — which
//! is what [`CallSite`] does. It is a parameter type rather than a
//! statement in each body because the engine converts parameters
//! synchronously, on the calling stack, before the body exists.
//!
//! A binding takes one and scopes its body with it:
//!
//! ```ignore
//! pub async fn click<'js>(&self, ctx: Ctx<'js>, site: CallSite, opts: Opt<Value<'js>>) -> Result<()> {
//!   site.scope(async move { ... }).await
//! }
//! ```
//!
//! The scope is a task-local rather than a slot on the VM because
//! `Promise.all([a.click(), b.click()])` has two call sites in flight at
//! once, and a slot would report the second for both.
//!
//! Positions arrive as coordinates in the bundle `QuickJS` actually ran, so
//! they are mapped back through that bundle's source map before anyone
//! sees them: `--debug`'s `pauseAt` matches what the user typed, and the
//! trace viewer's Source tab needs a file that exists on disk.

use std::sync::Arc;

use ferridriver::trace::{CallOrigin, StackFrame};
use ferrijs::js::{Ctx, FromParam, ParamRequirement, ParamsAccessor};

/// The position an API call was written at, captured when the call
/// crossed from JS into Rust.
///
/// The origin is empty unless something is going to read it
/// ([`call_origins_wanted`]). The stack always comes along: an error thrown
/// once the browser has answered has no script on the engine's own.
///
/// [`call_origins_wanted`]: ferridriver::trace::call_origins_wanted
pub struct CallSite(
  CallOrigin,
  Option<ferridriver::abort::AbortSignal>,
  Option<Call>,
  Option<Arc<super::page::ExposedCalls>>,
);

/// A call as an error of it tells: its name (`page.click`) and stack.
#[derive(Clone)]
struct Call {
  name: Option<Arc<str>>,
  stack: Arc<str>,
}

tokio::task_local! {
  static CALL: Call;
}

/// The name of the call that is being answered, and its stack in the user's own
/// source.
pub(crate) fn call_answered(ctx: &Ctx<'_>) -> (Option<Arc<str>>, Option<String>) {
  match CALL.try_with(Call::clone) {
    Ok(call) => (call.name, Some(remap_stack(ctx, &call.stack))),
    Err(_) => (None, None),
  }
}

fn capture_call(params: &ParamsAccessor<'_, '_>) -> Option<Call> {
  let ctx = params.ctx();
  let error: ferrijs::js::Constructor<'_> = ctx.globals().get("Error").ok()?;
  let error: ferrijs::js::Object<'_> = error.construct(("",)).ok()?;
  let stack: String = error.get("stack").ok()?;
  // The first frame is the method itself: `at goto (native)`.
  let (method, frames) = stack.split_once('\n')?;
  let method = method
    .trim_start()
    .strip_prefix("at ")
    .and_then(|at| at.strip_suffix(" (native)"));
  let name = class_name(&params.this())
    .zip(method)
    .map(|(class, method)| format!("{class}.{method}"));
  Some(Call {
    name: name.map(Arc::from),
    stack: Arc::from(frames),
  })
}

/// What Playwright calls the object a method belongs to.
fn class_name(this: &ferrijs::js::Value<'_>) -> Option<&'static str> {
  use super::{
    browser::BrowserJs, cdp_session::CdpSessionJs, context::BrowserContextJs, element_handle::ElementHandleJs,
    frame::FrameJs, keyboard::KeyboardJs, locator::LocatorJs, mouse::MouseJs, network::RequestJs, network::ResponseJs,
    network::RouteJs, page::PageJs, worker::WorkerJs,
  };
  macro_rules! named {
    ($($class:ty => $name:literal),* $(,)?) => {
      $(if ferrijs::js::Class::<$class>::from_value(this).is_ok() {
        return Some($name);
      })*
    };
  }
  named!(
    LocatorJs => "locator",
    PageJs => "page",
    FrameJs => "frame",
    ElementHandleJs => "elementHandle",
    BrowserContextJs => "browserContext",
    KeyboardJs => "keyboard",
    MouseJs => "mouse",
    BrowserJs => "browser",
    RouteJs => "route",
    RequestJs => "request",
    ResponseJs => "response",
    WorkerJs => "worker",
    CdpSessionJs => "cdpSession",
  );
  None
}

impl CallSite {
  /// No call site — for a caller reaching a binding method from Rust
  /// rather than from JS, where there is no user source position to
  /// report.
  #[must_use]
  pub fn none() -> Self {
    Self(CallOrigin::default(), None, None, None)
  }

  /// Run `fut` attributed to this call site. What the page called of the script
  /// meanwhile has begun when it is done.
  ///
  /// An empty site leaves whatever scope is already in effect alone: one
  /// binding method delegating to another passes [`CallSite::none`], and
  /// the inner call belongs to the outer one's call site, not to nothing.
  ///
  /// Returns the future rather than being an `async fn`, and picks between
  /// the two paths with an `Either` rather than a branch inside one: both
  /// would otherwise hold `fut` in more than one state of the same state
  /// machine, and every browser action would carry two copies of itself.
  pub fn scope<F: std::future::Future>(self, fut: F) -> impl std::future::Future<Output = F::Output> {
    let fut = ferridriver::abort::scope(self.1, fut);
    let fut = match self.2 {
      Some(call) => futures::future::Either::Left(CALL.scope(call, fut)),
      None => futures::future::Either::Right(fut),
    };
    let fut = if self.0.location.is_none() && self.0.script.is_none() {
      futures::future::Either::Left(fut)
    } else {
      futures::future::Either::Right(ferridriver::trace::with_call_origin(self.0, fut))
    };
    let exposed = self.3;
    futures::FutureExt::then(fut, |done| async move {
      if let Some(exposed) = exposed {
        exposed.begun().await;
      }
      done
    })
  }

  /// The captured origin, for a caller that has to build the future
  /// separately from awaiting it.
  #[must_use]
  pub fn origin(self) -> CallOrigin {
    self.0
  }
}

impl<'js> FromParam<'js> for CallSite {
  // Consumes no argument: it reads the caller, not what the caller passed.
  fn param_requirement() -> ParamRequirement {
    ParamRequirement::none()
  }

  fn from_param<'a>(params: &mut ParamsAccessor<'a, 'js>) -> ferrijs::js::Result<Self> {
    let signal = crate::bindings::abort::of_call(params)?;
    let exposed = super::page::exposed_calls(params.ctx());
    Ok(Self(capture(params.ctx()), signal, capture_call(params), Some(exposed)))
  }
}

/// The whole calling stack, in bundled coordinates, captured at the
/// boundary.
///
/// A parameter type for the same reason [`CallSite`] is one, and it
/// matters more here: an `Async` binding body first runs when the VM
/// executor polls it, by which time the frames a boxed `test.step` has
/// to name are gone. Taking it as a parameter runs the capture
/// synchronously, on the calling stack.
pub struct CallFrames(pub Vec<(String, u32, u32)>);

impl<'js> FromParam<'js> for CallFrames {
  fn param_requirement() -> ParamRequirement {
    ParamRequirement::none()
  }

  fn from_param<'a>(params: &mut ParamsAccessor<'a, 'js>) -> ferrijs::js::Result<Self> {
    Ok(Self(capture_frames(params.ctx())))
  }
}

/// Where the call was written in the source, whoever is or is not reading
/// call sites.
pub struct WrittenAt(pub Option<ferridriver_test::snapshot::rebaseline::WrittenAt>);

impl<'js> FromParam<'js> for WrittenAt {
  fn param_requirement() -> ParamRequirement {
    ParamRequirement::none()
  }

  fn from_param<'a>(params: &mut ParamsAccessor<'a, 'js>) -> ferrijs::js::Result<Self> {
    let ctx = params.ctx();
    let position =
      capture_frame(ctx).and_then(|(file, line, column)| ferrijs::source_map::remap(ctx, &file, line, column));
    Ok(Self(position.map(|at| {
      ferridriver_test::snapshot::rebaseline::WrittenAt {
        file: at.file.into(),
        line: at.line,
        column: at.column,
      }
    })))
  }
}

/// Capture the calling JS frame, mapped back to the original source.
#[must_use]
pub fn capture(ctx: &Ctx<'_>) -> CallOrigin {
  if !ferridriver::trace::call_origins_wanted() {
    return CallOrigin::default();
  }
  CallOrigin {
    location: capture_frame(ctx).and_then(|(file, line, column)| remap(ctx, &file, line, column)),
    // A session has an identity of its own; elsewhere it is the test that calls.
    script: ferrijs::host::with(ctx, |id: &mut ScriptIdUd| Arc::clone(&id.0))
      .or_else(|| Some(ferrijs_test::test_api::current_test(ctx)?.call_owner().into())),
  }
}

// ── Bundles registered for remapping ───────────────────────────────────
//
// The registry is the runtime's (`ferrijs::source_map`); one per realm,
// read by the runtime's own error remap and by the call sites here.

/// The script identity a gate uses to recognise its own calls.
struct ScriptIdUd(Arc<str>);

pub use ferrijs::source_map::{caller_source_file, register_bundle, remap_stack};

/// Install the script identity a gate uses to recognise its own calls.
pub fn set_script_id(ctx: &Ctx<'_>, id: &str) {
  ferrijs::host::set(ctx, ScriptIdUd(Arc::from(id)));
}

/// Translate a bundled `line:col` back to the original source through
/// the map of the bundle the frame names.
fn remap(ctx: &Ctx<'_>, file: &str, line: u32, column: u32) -> Option<StackFrame> {
  let position = ferrijs::source_map::remap(ctx, file, line, column)?;
  Some(StackFrame {
    file: position.file,
    line: position.line,
    column: position.column,
  })
}

pub(crate) use ferrijs::source_map::{capture_frame, capture_frames};

#[cfg(test)]
mod tests {
  use ferrijs::source_map::parse_js_frames;

  #[test]
  fn skips_the_capture_frame_and_reads_the_caller() {
    // The `eval_script` frame is the capture itself and `native` is the
    // binding it was called from; the caller is the first module frame.
    let stack = "Error\n    at eval_script:1:4\n    at register (native)\n    at ferridriver-tests.js:42:7\n    at ferridriver-tests.js:1:1";
    let (file, line, col) = parse_js_frames(stack).into_iter().next().expect("a module frame");
    assert_eq!((file.as_str(), line, col), ("ferridriver-tests.js", 42, 7));
  }

  #[test]
  fn a_stack_with_no_module_frame_yields_nothing() {
    assert_eq!(parse_js_frames("    at native\n"), [] as [(String, u32, u32); 0]);
  }

  #[test]
  fn every_module_frame_is_kept_for_a_boxed_step() {
    let stack = "Error\n    at eval_script:1:4\n    at step (native)\n    at helpers.ts:9:5\n    at spec.ts:15:3\n    at spec.ts:40:1";
    let frames = parse_js_frames(stack);
    assert_eq!(
      frames.iter().map(|(f, l, _)| (f.as_str(), *l)).collect::<Vec<_>>(),
      vec![("helpers.ts", 9), ("spec.ts", 15), ("spec.ts", 40)]
    );
  }
}
