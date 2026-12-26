//! Snapshot / screenshot / aria matchers for `Expect<P>` where `P: AsSubject<Page>`.
//! The url / title matchers live in [`ferridriver_expect::page`].

use ferridriver::Page;
use ferridriver_expect::{AsSubject, Expect, Matcher};

use super::ScreenshotMatcherOptions;
use super::locator::{SnapshotMeta, capture_page_ref_with_options, run_screenshot_matcher};
use crate::model::TestFailure;

/// Snapshot matchers for `expect(page)`. Import via
/// `use ferridriver_test::expect::PageSnapshotMatchers;`.
pub trait PageSnapshotMatchers {
  /// Playwright `toHaveScreenshot(name, options?)`: compare the page's
  /// screenshot to a baseline image. Options chain through
  /// [`super::ScreenshotSetters`].
  fn to_have_screenshot<'a>(&'a self, name: &'a str) -> Matcher<'a, ScreenshotMatcherOptions, TestFailure>;
}

impl<P: AsSubject<Page> + Sync> PageSnapshotMatchers for Expect<P> {
  fn to_have_screenshot<'a>(&'a self, name: &'a str) -> Matcher<'a, ScreenshotMatcherOptions, TestFailure> {
    let (page, meta) = (self.subject.as_subject(), SnapshotMeta::from_expect(self));
    Matcher::new(move |options: ScreenshotMatcherOptions, timeout| {
      Box::pin(have_screenshot_impl(page, meta, name, options.within(timeout)))
    })
  }
}

async fn have_screenshot_impl(
  page: &Page,
  meta: SnapshotMeta<'_>,
  name: &str,
  options: ScreenshotMatcherOptions,
) -> Result<(), TestFailure> {
  run_screenshot_matcher(crate::current_test(), meta, name, options, |opts| async move {
    capture_page_ref_with_options(page, &opts).await
  })
  .await
}
