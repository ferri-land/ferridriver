//! `DownloadJs` — `QuickJS` binding for
//! [`ferridriver::download::Download`].
//!
//! Mirrors Playwright's client-side `Download` class from
//! `packages/playwright-core/src/client/download.ts`:
//! sync `url()` / `suggestedFilename()` accessors + async `path()` /
//! `saveAs(path)` / `cancel()` / `delete()` / `failure()`.

use ferridriver::download::Download as CoreDownload;

use crate::bindings::convert::FerriResultCtxExt;

#[ferrijs::class(rename = "Download")]
pub struct DownloadJs {
  inner: CoreDownload,
}

impl DownloadJs {
  #[must_use]
  pub fn new(inner: CoreDownload) -> Self {
    Self { inner }
  }
}

#[ferrijs::methods]
impl DownloadJs {
  /// Playwright: `download.url(): string`.
  #[js(rename = "url")]
  #[must_use]
  pub fn url(&self) -> String {
    self.inner.url().to_string()
  }

  /// Playwright: `download.suggestedFilename(): string`.
  #[js(rename = "suggestedFilename")]
  #[must_use]
  pub fn suggested_filename(&self) -> String {
    self.inner.suggested_filename()
  }

  /// Playwright: `download.page(): Page`. Answers `null` only when the
  /// owning page has already been closed (the Rust weak-backref model
  /// surfaces that case; Playwright's TS type is non-nullable).
  ///
  /// # Errors
  ///
  /// Throws when the page's object cannot be created or restored in this context.
  #[js(rename = "page")]
  pub fn page<'js>(
    &self,
    #[expect(
      clippy::needless_pass_by_value,
      reason = "the engine hands a method its `Ctx` by value"
    )]
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<crate::bindings::convert::Null<ferrijs::js::Class<'js, crate::bindings::page::PageJs>>> {
    let page = self.inner.page();
    Ok(crate::bindings::convert::Null(
      page
        .map(|page| crate::bindings::identity::page_object(&ctx, page))
        .transpose()?,
    ))
  }

  /// Playwright: `download.path(): Promise<string>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the download failed or was cancelled.
  #[js(rename = "path")]
  pub async fn path(&self, ctx: ferrijs::js::Ctx<'_>) -> ferrijs::js::Result<String> {
    let p = self.inner.path().await.into_js_with(&ctx)?;
    Ok(p.to_string_lossy().into_owned())
  }

  /// Playwright: `download.saveAs(path): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with a `PermissionDeniedError` when the realm's write grant refuses `path`, or the core
  /// error when the download failed or the copy cannot be written.
  #[js(rename = "saveAs")]
  pub async fn save_as(&self, ctx: ferrijs::js::Ctx<'_>, path: String) -> ferrijs::js::Result<()> {
    crate::bindings::convert::writable(&ctx, std::path::Path::new(&path))?;
    self
      .inner
      .save_as(&std::path::PathBuf::from(path))
      .await
      .into_js_with(&ctx)
  }

  /// Playwright: `download.cancel(): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the download cannot be cancelled.
  #[js(rename = "cancel")]
  pub async fn cancel(&self, ctx: ferrijs::js::Ctx<'_>) -> ferrijs::js::Result<()> {
    self.inner.cancel().await.into_js_with(&ctx)
  }

  /// Playwright: `download.delete(): Promise<void>`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error when the downloaded file cannot be deleted.
  #[js(rename = "delete")]
  pub async fn delete(&self, ctx: ferrijs::js::Ctx<'_>) -> ferrijs::js::Result<()> {
    self.inner.delete().await.into_js_with(&ctx)
  }

  /// Playwright: `download.failure(): Promise<string | null>`.
  #[js(rename = "failure")]
  pub async fn failure(&self) -> crate::bindings::convert::Null<String> {
    crate::bindings::convert::Null(self.inner.failure().await)
  }

  /// Playwright: `download.createReadStream(): Promise<Readable>`.
  ///
  /// Returns a Node-compatible `node:stream` `Readable` that streams the
  /// downloaded file asynchronously in chunks as `Buffer`s with backpressure
  /// and prompt file-handle cleanup on EOF or `destroy()`.
  ///
  /// # Errors
  ///
  /// Rejects with the core error if the download failed, was cancelled, or the
  /// file cannot be opened.
  #[js(rename = "createReadStream")]
  pub async fn create_read_stream<'js>(
    &self,
    ctx: ferrijs::js::Ctx<'js>,
  ) -> ferrijs::js::Result<ferrijs::js::Value<'js>> {
    let file = self.inner.create_read_stream().await.into_js_with(&ctx)?;
    Ok(ferrijs::node::readable(&ctx, file)?.into_value())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[tokio::test]
  async fn create_read_stream_yields_node_readable_buffer_chunks_in_quickjs() {
    let dir = std::env::temp_dir().join(format!("fd-download-stream-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let payload: Vec<u8> = (0..150_000usize).map(|i| u8::try_from(i % 251).unwrap_or(0)).collect();
    let file_path = dir.join("artifact.bin");
    std::fs::write(&file_path, &payload).unwrap();

    let download = CoreDownload::new_resolved_for_test(file_path.clone(), None);
    let failed_download = CoreDownload::new_resolved_for_test(dir.join("missing.bin"), Some("canceled".into()));

    let runtime = ferrijs::Runtime::builder().build().await.unwrap();
    runtime
      .with_sync(move |ctx| {
        ctx.globals().set(
          "__dl",
          ferrijs::js::Class::instance(ctx.clone(), DownloadJs::new(download))?,
        )?;
        ctx.globals().set(
          "__dlFailed",
          ferrijs::js::Class::instance(ctx.clone(), DownloadJs::new(failed_download))?,
        )?;
        Ok::<(), ferrijs::js::Error>(())
      })
      .await
      .unwrap()
      .unwrap();

    let run = runtime
      .eval_script(
        r"
        const { Readable } = await import('node:stream');
        const stream = await __dl.createReadStream();
        const isReadable = stream instanceof Readable;
        const chunks = [];
        let allBuffers = true;
        for await (const chunk of stream) {
          if (!Buffer.isBuffer(chunk)) allBuffers = false;
          chunks.push(chunk);
        }
        const combined = Buffer.concat(chunks);
        let failedErr = null;
        try {
          await __dlFailed.createReadStream();
        } catch (e) {
          failedErr = String(e);
        }
        return {
          isReadable,
          allBuffers,
          chunkCount: chunks.length,
          byteLength: combined.length,
          firstByte: combined[0],
          lastByte: combined[combined.length - 1],
          failedErr,
        };
        ",
        &[],
        ferrijs::RunOptions::default(),
      )
      .await;
    let result = run.result.expect("script should succeed");

    assert_eq!(result["isReadable"], true);
    assert_eq!(result["allBuffers"], true);
    assert!(
      result["chunkCount"].as_u64().unwrap() >= 2,
      "expected multi-chunk read: {result}"
    );
    assert_eq!(result["byteLength"], 150_000);
    assert_eq!(result["firstByte"], i64::from(payload[0]));
    assert_eq!(result["lastByte"], i64::from(*payload.last().unwrap()));
    assert!(
      result["failedErr"].as_str().unwrap_or("").contains("canceled"),
      "expected canceled error: {result}"
    );

    let _ = std::fs::remove_dir_all(&dir);
  }
}
