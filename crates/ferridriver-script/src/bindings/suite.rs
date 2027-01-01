//! What ferridriver adds to `test` of `ferrijs-test`: Playwright's options, the fixtures made
//! from them, and what `@playwright/test` exports beside the test API.

use std::sync::{Arc, LazyLock};

use ferridriver::Feature;
use ferridriver::http_client::HttpClient;
use ferridriver_test::browser_host::ContextOptions;
use ferridriver_test::fixture::{FixturePool, FixtureScope};
use ferridriver_test::needs::NEEDS;
use ferrijs::js::{Class, Ctx, Object, Property, Result, Value};
use ferrijs_test::test_api::namespace;
use ferrijs_test::{FixtureRequest, HostFixture, RealmFactory, TestApi};

use super::browser_type::browser_type_names;
use super::context::BrowserContextJs;
use super::convert::{json_to_js, serde_from_js, throw_named};
use super::http_client::HttpClientJs;

/// Every built-in option that a context is made from.
pub const CONTEXT_OPTIONS: &[&str] = &[
  "acceptDownloads",
  "actionTimeout",
  "baseURL",
  "bypassCSP",
  "clientCertificates",
  "colorScheme",
  "contrast",
  "deviceScaleFactor",
  "extraHTTPHeaders",
  "forcedColors",
  "geolocation",
  "hasTouch",
  "httpCredentials",
  "ignoreHTTPSErrors",
  "isMobile",
  "javaScriptEnabled",
  "locale",
  "locateOnlyVisible",
  "navigationTimeout",
  "offline",
  "permissions",
  "proxy",
  "reducedMotion",
  "screen",
  "serviceWorkers",
  "storageState",
  "strictSelectors",
  "testIdAttribute",
  "timezoneId",
  "userAgent",
  "viewport",
];

/// Options of the worker and its browser, which a test only reads.
const READ_OPTIONS: &[&str] = &[
  "backend",
  "browserName",
  "channel",
  "connectOptions",
  "contextOptions",
  "defaultBrowserType",
  "device",
  "headless",
  "instance",
  "launchOptions",
  "screenshot",
  "trace",
  "transport",
  "video",
];

/// What Playwright's fixture is when neither the config nor `test.use` says.
fn default_of(name: &str) -> Option<serde_json::Value> {
  Some(match name {
    "acceptDownloads" | "javaScriptEnabled" | "headless" => true.into(),
    "actionTimeout" | "navigationTimeout" => 0.into(),
    "contextOptions" | "launchOptions" => serde_json::json!({}),
    "browserName" | "defaultBrowserType" => ferridriver::Product::DEFAULT.name().into(),
    "screenshot" | "trace" | "video" => "off".into(),
    "testIdAttribute" => "data-testid".into(),
    "bypassCSP" | "hasTouch" | "ignoreHTTPSErrors" | "isMobile" | "locateOnlyVisible" | "offline"
    | "strictSelectors" => false.into(),
    "colorScheme" => "light".into(),
    "locale" => "en-US".into(),
    "serviceWorkers" => "allow".into(),
    "viewport" => serde_json::json!({ "width": 1280, "height": 720 }),
    _ => return None,
  })
}

/// Members of the test module that are not of the test API.
pub(crate) static TEST_EXPORTS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
  let named = [
    // Not Playwright's: a sign-in behind an authenticator app is the usual reason a suite reaches
    // for a helper library, and tests import from here.
    "totp",
    "analyzeTrace",
    "HeapSnapshot",
    "defineConfig",
    "defineTestConfig",
    "devices",
    "selectors",
    "_android",
    "request",
    "errors",
  ];
  named.into_iter().chain(browser_type_names()).collect()
});

/// The test API with what ferridriver adds to it, for a realm that is built elsewhere.
pub struct TestSurface;

impl RealmFactory for TestSurface {
  fn builder(&self) -> ferrijs::Builder {
    ferrijs::Runtime::builder()
  }

  fn test_specifiers(&self) -> Vec<String> {
    vec!["@ferridriver/test".to_owned()]
  }

  fn test_exports(&self) -> &'static [&'static str] {
    &TEST_EXPORTS
  }

  fn script_globals(&self) -> &'static [&'static str] {
    &["page", "context", "browser", "request"]
  }

  fn details(&self) -> &'static [&'static str] {
    &[NEEDS]
  }

  fn read_detail(&self, _: &str, value: serde_json::Value) -> std::result::Result<Vec<String>, String> {
    let names = match value {
      serde_json::Value::String(name) => vec![name],
      names => serde_json::from_value(names).map_err(|_| "is a feature or a list of features".to_owned())?,
    };
    for name in &names {
      name.parse::<Feature>().map_err(|unknown| unknown.to_string())?;
    }
    Ok(names)
  }

  /// A `device` stands for the options that describe it.
  fn settle_use(&self, options: &mut serde_json::Map<String, serde_json::Value>) {
    ferridriver_test::config::expand_device_keys(options);
  }

  /// `contextOptions` says what neither the config nor the test names.
  fn complete_use(&self, options: &mut serde_json::Map<String, serde_json::Value>) {
    ferridriver_test::config::expand_context_options(options);
  }

  fn install_test(&self, api: &TestApi<'_, '_>) -> Result<()> {
    api.add_fixtures(&options(api.ctx())?)?;
    FIXTURES.iter().try_for_each(|fixture| api.add_fixture(*fixture))
  }
}

/// `{ name: [default, { option: true }] }`, as `test.extend` takes options.
fn options<'js>(ctx: &Ctx<'js>) -> Result<Object<'js>> {
  let options = Object::new(ctx.clone())?;
  // The address may be that of a server which starts with the run.
  let names = CONTEXT_OPTIONS.iter().filter(|name| **name != "baseURL");
  for name in names.chain(READ_OPTIONS) {
    let details = Object::new(ctx.clone())?;
    details.set("option", true)?;
    if READ_OPTIONS.contains(name) && *name != "contextOptions" {
      details.set("scope", "worker")?;
    }
    let entry = ferrijs::js::Array::new(ctx.clone())?;
    match default_of(name) {
      Some(value) => entry.set(0, json_to_js(ctx, &value)?)?,
      None => entry.set(0, Value::new_undefined(ctx.clone()))?,
    }
    entry.set(1, details)?;
    options.set(*name, entry)?;
  }
  Ok(options)
}

const FIXTURES: &[HostFixture] = &[
  HostFixture {
    name: "baseURL",
    scope: FixtureScope::Test,
    is_step: false,
    each_test: false,
    takes: &[],
    needs: &[],
    make: |request| {
      Box::pin(async move {
        let used = request
          .use_options
          .get("baseURL")
          .and_then(|url| url.as_str().map(str::to_owned));
        match used.or_else(ferridriver_test::config::run_base_url) {
          Some(url) => ferrijs::js::IntoJs::into_js(url, &request.ctx),
          None => Ok(Value::new_undefined(request.ctx)),
        }
      })
    },
  },
  HostFixture {
    name: "playwright",
    scope: FixtureScope::Worker,
    is_step: false,
    each_test: false,
    takes: &[],
    needs: &[],
    make: |request| Box::pin(async move { Ok(super::native_modules::playwright_library(&request.ctx)?.into_value()) }),
  },
  HostFixture {
    name: "browser",
    // One worker has one, whose `newContext` goes by the options of the test that runs.
    scope: FixtureScope::Worker,
    is_step: false,
    each_test: true,
    takes: &[],
    needs: &["browser"],
    make: |request| {
      Box::pin(async move {
        let pool = settled_pool(&request).await?;
        let browser: Arc<ferridriver::Browser> = taken(&request.ctx, pool.get("browser").await)?;
        let browser = super::identity::replace_browser(&request.ctx, Arc::unwrap_or_clone(browser))?;
        Ok(browser.into_value())
      })
    },
  },
  HostFixture {
    name: "context",
    scope: FixtureScope::Test,
    is_step: false,
    each_test: false,
    takes: CONTEXT_OPTIONS,
    needs: &["context"],
    make: |request| {
      Box::pin(async move {
        let pool = settled_pool(&request).await?;
        let context: Arc<ferridriver::BrowserContext> = taken(&request.ctx, pool.get("context").await)?;
        let context = super::identity::context_object(&request.ctx, Arc::unwrap_or_clone(context))?;
        Ok(context.into_value())
      })
    },
  },
  HostFixture {
    name: "page",
    scope: FixtureScope::Test,
    is_step: false,
    each_test: false,
    // A suite may have a `context` of its own, whose page it is then.
    takes: &["context"],
    needs: &["page"],
    make: |request| {
      Box::pin(async move {
        let ctx = &request.ctx;
        let pool = pool_of(&request)?;
        let context: Value<'_> = request.fixtures.get("context")?;
        let given = Class::<BrowserContextJs>::from_value(&context).map(|context| context.borrow().core());
        let own = pool.try_get_cached::<ferridriver::BrowserContext>("context");
        let page = match given {
          Ok(given) if own.is_none_or(|own| own.composite() != given.composite()) => {
            taken(ctx, given.new_page().await.map_err(Into::into))?
          },
          _ => Arc::unwrap_or_clone(taken(ctx, pool.get::<ferridriver::Page>("page").await)?),
        };
        let vm = ferrijs::vm_handle(ctx).ok_or_else(|| throw_named(ctx, "Error", "the realm is closing"))?;
        super::page_object(ctx, page, vm)
      })
    },
  },
  HostFixture {
    name: "request",
    scope: FixtureScope::Test,
    is_step: false,
    each_test: false,
    takes: CONTEXT_OPTIONS,
    needs: &["request"],
    make: |request| {
      Box::pin(async move {
        let pool = settled_pool(&request).await?;
        let client: Arc<HttpClient> = taken(&request.ctx, pool.get("request").await)?;
        Ok(Class::instance(request.ctx.clone(), HttpClientJs::new(client))?.into_value())
      })
    },
  },
];

fn taken<T>(ctx: &Ctx<'_>, taken: ferridriver_test::Result<T>) -> Result<T> {
  taken.map_err(|failure| throw_named(ctx, failure.name.as_deref().unwrap_or("Error"), failure.message))
}

fn pool_of(request: &FixtureRequest<'_>) -> Result<FixturePool> {
  let pool = request.pool.clone();
  pool.ok_or_else(|| throw_named(&request.ctx, "Error", "there is no browser outside of a test"))
}

/// The runner's fixtures, once they are told of the options that the suite makes itself with
/// `test.extend`.
async fn settled_pool(request: &FixtureRequest<'_>) -> Result<FixturePool> {
  let ctx = &request.ctx;
  let pool = pool_of(request)?;
  // A scenario has its context before its steps say what they take.
  if !pool.has_fixture("context_options") {
    return Ok(pool);
  }
  let mut made = serde_json::Map::new();
  for name in CONTEXT_OPTIONS {
    let value: Value<'_> = request.fixtures.get(*name)?;
    // `viewport: null` is a setting; elsewhere null is what is not set.
    let written = request.use_options.get(*name);
    let written = written.filter(|value| !value.is_null() || *name == "viewport");
    let written = written.cloned().or_else(|| default_of(name));
    if value.is_undefined() {
      continue;
    }
    let value: serde_json::Value = serde_from_js(ctx, value)?;
    if written.as_ref() != Some(&value) {
      made.insert((*name).to_owned(), value);
    }
  }
  if made.is_empty() {
    return Ok(pool);
  }
  let options: Arc<ContextOptions> = taken(ctx, pool.get("context_options").await)?;
  options.make_from(&serde_json::Value::Object(made));
  Ok(pool)
}

/// Put the test API on `ferridriver`, and what else the test module exports on `test`. Neither
/// `test` nor `baseTest` can be replaced there: they are what a module that has imported them
/// already holds.
///
/// # Errors
///
/// When a property cannot be set.
pub(crate) fn install(ctx: &Ctx<'_>) -> Result<()> {
  let api = namespace(ctx)?;
  let ferridriver = super::runtime::ensure_ferridriver(ctx)?;
  for name in ["test", "baseTest"] {
    let value: Value<'_> = api.get(name)?;
    ferridriver.prop(name, Property::from(value).enumerable())?;
  }
  for name in ["describe", "mergeTests"] {
    ferridriver.set(name, api.get::<_, Value<'_>>(name)?)?;
  }
  super::define_config::install(ctx)?;
  ferridriver.set("selectors", super::selectors::make_selectors_object(ctx)?)
}
