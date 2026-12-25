//! `@ferridriver/extension`: what an extension's module imports.

use ferrijs::js::{Ctx, Function, Object, Result};

pub(crate) const SPECIFIER: &str = "@ferridriver/extension";

pub(crate) struct ExtensionModule;

impl ferrijs::ObjectModule for ExtensionModule {
  const EXPORTS: &'static [&'static str] = &["defineExtension", "jsonSchema"];

  fn build<'js>(ctx: &Ctx<'js>) -> Result<Object<'js>> {
    let module = Object::new(ctx.clone())?;
    // Both are there for the types of what they are given: a definition is plain
    // data, which the host reads from the default export.
    let define = Function::new(ctx.clone(), as_given)?.with_name("defineExtension")?;
    module.set("defineExtension", define)?;
    let schema = Function::new(ctx.clone(), as_given)?.with_name("jsonSchema")?;
    module.set("jsonSchema", schema)?;
    Ok(module)
  }
}

fn as_given(given: Object<'_>) -> Object<'_> {
  given
}
