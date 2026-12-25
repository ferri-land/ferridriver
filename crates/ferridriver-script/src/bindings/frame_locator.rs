//! `FrameLocatorJs` -- `QuickJS` wrapper for
//! [`ferridriver::locator::FrameLocator`].
//!
//! Mirrors Playwright's `FrameLocator` interface
//! (`packages/playwright-core/types/types.d.ts` —
//! search `interface FrameLocator`). Construct via `page.frameLocator`,
//! `frame.frameLocator`, `locator.contentFrame`, or
//! `locator.frameLocator`.

use ferridriver::locator::FrameLocator;
use ferrijs::js::{Ctx, Opt};

use crate::bindings::convert::FerriResultCtxExt;

use super::locator::LocatorJs;

#[ferrijs::class(rename = "FrameLocator")]
pub struct FrameLocatorJs {
  pub(crate) inner: FrameLocator,
}

impl FrameLocatorJs {
  #[must_use]
  pub fn new(inner: FrameLocator) -> Self {
    Self { inner }
  }
}

crate::bindings::macros::qjs_impl! {
  impl FrameLocatorJs {
    @mixin locator_queries(required_frame_locator);

    /// Playwright: `frameLocator.locator(selectorOrLocator: string | Locator,
    /// options?: LocatorOptions): Locator`.
    ///
    /// # Errors
    ///
    /// Throws a `TypeError` when `selectorOrLocator` is not a selector string, a `Locator` or a
    /// `{ selector }` object, or when `options` is not an object of the documented shape.
    #[js(rename = "locator")]
    pub fn locator<'js>(
      &self,
      ctx: Ctx<'js>,
      selector_or_locator: ferrijs::js::Value<'js>,
      options: Opt<ferrijs::js::Value<'js>>,
    ) -> ferrijs::js::Result<LocatorJs> {
      let (like, filter) = crate::bindings::locator::lower_locator_args(&ctx, &selector_or_locator, options, true)?;
      Ok(LocatorJs::new(match filter {
        Some(f) => self.inner.locator_with(like, &f),
        None => self.inner.locator(like),
      }))
    }

    #[js(rename = "owner")]
    #[must_use]
    pub fn owner(&self) -> LocatorJs {
      LocatorJs::new(self.inner.owner())
    }

    /// Playwright's `frameLocator.first()`.
    ///
    /// # Errors
    ///
    /// Throws a `FerriError` on `frameLocator()`, which names no iframe to pick from.
    #[js(rename = "first")]
    pub fn first(&self, ctx: Ctx<'_>) -> ferrijs::js::Result<FrameLocatorJs> {
      self.inner.try_nth(0).map(FrameLocatorJs::new).into_js_with(&ctx)
    }

    /// Playwright's `frameLocator.last()`.
    ///
    /// # Errors
    ///
    /// Throws a `FerriError` on `frameLocator()`, which names no iframe to pick from.
    #[js(rename = "last")]
    pub fn last(&self, ctx: Ctx<'_>) -> ferrijs::js::Result<FrameLocatorJs> {
      self.inner.try_nth(-1).map(FrameLocatorJs::new).into_js_with(&ctx)
    }

    /// Playwright's `frameLocator.nth(index)`.
    ///
    /// # Errors
    ///
    /// Throws a `FerriError` on `frameLocator()`, which names no iframe to pick from.
    #[js(rename = "nth")]
    pub fn nth(&self, ctx: Ctx<'_>, index: i32) -> ferrijs::js::Result<FrameLocatorJs> {
      self.inner.try_nth(index).map(FrameLocatorJs::new).into_js_with(&ctx)
    }
  }
}
