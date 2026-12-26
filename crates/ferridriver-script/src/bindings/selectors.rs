//! `selectors` of a script.

use ferrijs::js::{Ctx, Function, Object, Value};

use super::convert::ferri_throw;
use super::registry::throw_script_error;
use crate::error::ScriptError;

/// Playwright's `selectors`
/// (`packages/playwright-core/src/client/selectors.ts`): `register(name,
/// script, options)` and `setTestIdAttribute(attributeName)`.
///
/// Both rules are core's — the registry, the duplicate-name message, the
/// `Function | string | { path, content }` lowering — so this only
/// decides which of those shapes the caller passed.
pub(crate) fn make_selectors_object<'js>(ctx: &Ctx<'js>) -> ferrijs::js::Result<Object<'js>> {
  let obj = Object::new(ctx.clone())?;

  let register = Function::new(
    ctx.clone(),
    |ctx: Ctx<'js>, name: String, script: Value<'js>, options: ferrijs::js::Opt<Object<'js>>| {
      let lowered = if let Some(func) = script.as_function() {
        let source: String = func
          .as_object()
          .ok_or_else(|| {
            throw_script_error(
              &ctx,
              &ScriptError::internal("selectors.register: script must be a function".to_string()),
            )
          })?
          .get::<_, Function<'js>>("toString")?
          .call((ferrijs::js::This(func.clone()),))?;
        ferridriver::selectors::SelectorScript::Function(source)
      } else if let Some(source) = script.as_string() {
        ferridriver::selectors::SelectorScript::Source(source.to_string()?)
      } else if let Some(bag) = script.as_object() {
        match (
          bag.get::<_, Option<String>>("content")?,
          bag.get::<_, Option<String>>("path")?,
        ) {
          (Some(content), _) => ferridriver::selectors::SelectorScript::Source(content),
          (None, Some(path)) => {
            crate::bindings::convert::readable(&ctx, std::path::Path::new(&path))?;
            ferridriver::selectors::SelectorScript::Path(std::path::PathBuf::from(path))
          },
          (None, None) => {
            return Err(throw_script_error(
              &ctx,
              &ScriptError::internal("Either path or content property must be present".to_string()),
            ));
          },
        }
      } else {
        return Err(throw_script_error(
          &ctx,
          &ScriptError::internal(
            "selectors.register: script must be a function, a string, or { path } / { content }".to_string(),
          ),
        ));
      };

      let content_script = options
        .0
        .map(|o| o.get::<_, Option<bool>>("contentScript"))
        .transpose()?
        .flatten()
        .unwrap_or(false);
      let source = ferridriver::selectors::evaluation_script(&lowered).map_err(|e| ferri_throw(&ctx, &e))?;
      crate::bindings::identity::selectors(&ctx)
        .register(&name, &source, content_script)
        .map_err(|e| ferri_throw(&ctx, &e))?;
      // Playwright's `register` is `Promise<void>`; a suite may `.then`
      // it, so hand back a real promise rather than `undefined`.
      let (promise, resolve, _reject) = ferrijs::js::Promise::new(&ctx)?;
      resolve.call::<_, ()>(())?;
      Ok::<_, ferrijs::js::Error>(promise)
    },
  )?;
  obj.set("register", register)?;

  let set_test_id_attribute = Function::new(ctx.clone(), |ctx: Ctx<'js>, name: String| {
    crate::bindings::identity::selectors(&ctx).set_test_id_attribute(&name);
  })?;
  obj.set("setTestIdAttribute", set_test_id_attribute)?;
  Ok(obj)
}
