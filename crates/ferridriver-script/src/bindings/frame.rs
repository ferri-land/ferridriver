//! `FrameJs`: JS wrapper around `ferridriver::Frame`.
//!
//! Mirrors Playwright's `Frame` interface. Shared locator queries and
//! selector actions come from `qjs_impl!`.

use ferridriver::Frame;
use ferrijs::js::Opt;

use crate::bindings::convert::FerriResultCtxExt;

/// JS-visible wrapper around [`ferridriver::Frame`]. Constructed only by
/// `PageJs` / other `FrameJs` instances (`mainFrame`, `frames`, `frame`,
/// `parentFrame`, `childFrames`).
#[ferrijs::class(rename = "Frame")]
pub struct FrameJs {
  inner: Frame,
}

impl FrameJs {
  #[must_use]
  pub(crate) fn frame(&self) -> &Frame {
    &self.inner
  }

  pub(crate) fn new(inner: Frame) -> Self {
    Self { inner }
  }

  fn backend_page_id(&self) -> usize {
    self.inner.page().backend_page_id()
  }
}

crate::bindings::macros::qjs_impl! {
  impl FrameJs {
    @mixin locator_queries(optional_frame_locator);
    @mixin selector_surface();
    @mixin content_reading();

    #[js(get)]
    #[must_use]
    pub fn webmcp(&self) -> crate::bindings::web_mcp::WebMcpJs {
      crate::bindings::web_mcp::WebMcpJs::new(self.inner.webmcp())
    }

    /// Frame name (from the `<iframe name=...>` attribute). Sync.
    #[js(rename = "name")]
    #[must_use]
    pub fn name(&self) -> String {
      self.inner.name()
    }

    /// Frame URL. Sync.
    #[js(rename = "url")]
    #[must_use]
    pub fn url(&self) -> String {
      self.inner.url()
    }

    /// True when this is the top-level page frame. Sync.
    #[js(rename = "isMainFrame")]
    #[must_use]
    pub fn is_main_frame(&self) -> bool {
      self.inner.is_main_frame()
    }

    /// Parent frame (null for the main frame). Sync.
    ///
    /// # Errors
    ///
    /// Throws when the engine cannot create or restore the `Frame` object.
    #[js(rename = "parentFrame")]
    pub fn parent_frame<'js>(
      &self,
      ctx: ferrijs::js::Ctx<'js>,
    ) -> ferrijs::js::Result<crate::bindings::convert::Null<ferrijs::js::Class<'js, FrameJs>>> {
      let parent = self.inner.parent_frame();
      Ok(crate::bindings::convert::Null(
        parent
          .map(|frame| crate::bindings::identity::frame_object(&ctx, frame))
          .transpose()?,
      ))
    }

    /// Child frames of this frame. Sync.
    ///
    /// # Errors
    ///
    /// Throws when the engine cannot create or restore a `Frame` object.
    #[js(rename = "childFrames")]
    pub fn child_frames<'js>(
      &self,
      ctx: ferrijs::js::Ctx<'js>,
    ) -> ferrijs::js::Result<Vec<ferrijs::js::Class<'js, FrameJs>>> {
      self
        .inner
        .child_frames()
        .into_iter()
        .map(|frame| crate::bindings::identity::frame_object(&ctx, frame))
        .collect()
    }

    /// Whether this frame has been detached from the page. Sync.
    #[js(rename = "isDetached")]
    #[must_use]
    pub fn is_detached(&self) -> bool {
      self.inner.is_detached()
    }

    /// Playwright: `frame.goto(url, options?: { referer?, timeout?,
    /// waitUntil? }): Promise<Response | null>`.
    ///
    /// # Errors
    ///
    /// Rejects with a `TypeError` for a malformed `options` bag, and with the core error under its
    /// Playwright name, such as `TimeoutError`, when the navigation fails.
    #[js(rename = "goto")]
    pub async fn goto<'js>(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'js>,
      url: String,
      options: Opt<ferrijs::js::Value<'js>>,
    ) -> ferrijs::js::Result<crate::bindings::convert::Null<crate::bindings::identity::ResponseObject>> {
      call_site
        .scope(async move {
          let opts = crate::bindings::page::parse_goto_options(&ctx, options)?;
          crate::bindings::convert::navigable(&ctx, &self.inner.page().resolve_with_base_url(&url).await)?;
          let response = self.inner.goto(&url).maybe_options(opts).await.into_js_with(&ctx)?;
          Ok(response.map(|response| crate::bindings::identity::ResponseObject {
            response,
            page: Some(self.inner.page().clone()),
          }))
        })
        .await
        .map(crate::bindings::convert::Null)
    }

    /// Playwright: `frame.frameElement(): Promise<ElementHandle>`.
    ///
    /// # Errors
    ///
    /// Rejects with the core error under its Playwright name, such as `TargetClosedError`, when
    /// resolving the element fails.
    #[js(rename = "frameElement")]
    pub async fn frame_element(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'_>,
    ) -> ferrijs::js::Result<crate::bindings::element_handle::ElementHandleJs> {
      call_site
        .scope(async move {
          let handle = self.inner.frame_element().await.into_js_with(&ctx)?;
          Ok(crate::bindings::element_handle::ElementHandleJs::new(handle))
        })
        .await
    }

    /// Playwright: `frame.waitForNavigation(options?: { timeout?, url?,
    /// waitUntil? }): Promise<Response | null>`.
    #[js(rename = "waitForNavigation")]
    #[must_use]
    pub fn wait_for_navigation<'js>(
      &self,
      call_site: crate::bindings::CallSite,
      ctx: ferrijs::js::Ctx<'js>,
      options: Opt<ferrijs::js::Value<'js>>,
    ) -> ferrijs::js::Promised<
      impl std::future::Future<
        Output = ferrijs::js::Result<crate::bindings::convert::Null<crate::bindings::identity::ResponseObject>>,
      > + 'js,
    > {
      // Listening from the call: the navigation is usually started before
      // the promise is first awaited.
      let navigation = self.inner.wait_for_navigation();
      let opts = crate::bindings::convert::arm_now(&ctx, || {
        crate::bindings::page::parse_wait_for_navigation_options(&ctx, &options)
      });
      let page = self.inner.page().clone();
      ferrijs::js::Promised::from(call_site.scope(async move {
        let (mut opts, predicate) = opts.map_err(|deferred| deferred.raise(&ctx))?;
        let response = match predicate {
          None => navigation.options(opts).await,
          Some(predicate) => {
            crate::bindings::page::asking_url_predicate(&ctx, &predicate, |condition| {
              opts.url = Some(condition);
              navigation.options(opts).into_future()
            })
            .await?
          },
        };
        let response = response.into_js_with(&ctx)?;
        Ok(crate::bindings::convert::Null(
          response.map(|response| crate::bindings::identity::ResponseObject {
            response,
            page: Some(page),
          }),
        ))
      }))
    }

    /// Playwright: `frame.page(): Page`.
    ///
    /// # Errors
    ///
    /// Throws when the engine cannot create or restore the `Page` object.
    #[js(rename = "page")]
    pub fn page<'js>(
      &self,
      ctx: ferrijs::js::Ctx<'js>,
    ) -> ferrijs::js::Result<ferrijs::js::Class<'js, crate::bindings::page::PageJs>> {
      crate::bindings::identity::page_object(&ctx, self.inner.page().clone())
    }
  }
}
