//! Option bags of the methods that read what a page says.

use ferrijs::js::{Ctx, Opt, Value};
use serde::de::DeserializeOwned;

pub(crate) fn options<'js, T: DeserializeOwned + Default>(
  ctx: &Ctx<'js>,
  options: Opt<Value<'js>>,
) -> ferrijs::js::Result<T> {
  match options.0 {
    Some(options) if !options.is_undefined() && !options.is_null() => {
      crate::bindings::convert::serde_from_js(ctx, options)
    },
    _ => Ok(T::default()),
  }
}

#[cfg(test)]
mod tests {
  use super::options;
  use ferridriver::content::{LinkStyle, MarkdownOptions, Section, StructuredOptions};
  use ferrijs::js::Opt;

  #[test]
  fn bags_read_as_the_core_has_them() {
    ferrijs::js::bare(|ctx| {
      let none: MarkdownOptions = options(&ctx, Opt(None)).expect("no options");
      assert_eq!(none, MarkdownOptions::default());

      let bag = ctx
        .eval("({ main: true, links: 'reference', maxChars: 2048 })")
        .expect("eval options");
      let markdown: MarkdownOptions = options(&ctx, Opt(Some(bag))).expect("markdown options");
      assert_eq!(markdown.main, Some(true));
      assert_eq!(markdown.links, Some(LinkStyle::Reference));
      assert_eq!(markdown.max_chars, Some(2048));

      let bag = ctx
        .eval("({ selector: 'main', include: ['links', 'metadata'], schema: { type: 'object', required: ['title'] } })")
        .expect("eval options");
      let structured: StructuredOptions = options(&ctx, Opt(Some(bag))).expect("structured options");
      assert_eq!(structured.selector.as_deref(), Some("main"));
      assert_eq!(structured.include, Some(vec![Section::Links, Section::Metadata]));
      assert_eq!(structured.schema.expect("a schema")["required"][0], "title");

      let bag = ctx.eval("({ include: ['everything'] })").expect("eval options");
      assert!(options::<StructuredOptions>(&ctx, Opt(Some(bag))).is_err());
    })
    .expect("an engine");
  }
}
