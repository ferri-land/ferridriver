---
title: TypeScript API reference
description: Reference for @ferridriver/node (NAPI-RS for Node and Bun), @ferridriver/test (native QuickJS test runner), and @ferridriver/extension (custom MCP tools, fixtures, and config defaults).
---

# TypeScript API reference

Ferridriver exposes three TypeScript packages at `v0.9.0`, each targeting a specific workflow:

| Package | Where it runs | Purpose |
|---------|---------------|---------|
| **`@ferridriver/node`** | Node.js `>= 16` or Bun (NAPI-RS native addon) | Programmatic Playwright-compatible browser automation from Node or Bun |
| **`@ferridriver/test`** | Embedded QuickJS via `ferridriver test` (zero Node required) | Playwright-shaped test runner (`test`, `expect`, `defineConfig`, fixtures, BDD helpers, and `.d.ts` editor types) |
| **`@ferridriver/extension`** | Embedded QuickJS, in `ferridriver mcp`, `test` and `run` | Write extensions with `defineExtension` |

:::tip Editor autocomplete without `npm install`
Both `ferridriver init` and `ferridriver ext types` extract the exact `.d.ts` declarations for `@ferridriver/test` and `@ferridriver/extension` straight out of the `ferridriver` binary into `./node_modules` (or `-o <dir>`).
:::

---

## `@ferridriver/node`

Install in any Node.js or Bun project:

```bash
npm install @ferridriver/node
# or: bun add @ferridriver/node
```

### Browser factories & installers

| Export | Signature | Description |
|--------|-----------|-------------|
| `chromium` | `(options?: { transport?: 'pipe' \| 'ws' }) => BrowserType` | Chromium engine over CDP pipe (default) or WebSocket |
| `firefox` | `() => BrowserType` | Playwright's Firefox over Juggler; `channel: 'moz-firefox'` for Mozilla's over WebDriver BiDi |
| `webkit` | `() => BrowserType` | Playwright WebKit engine over WebKit Inspector pipe |
| `safari` | `() => BrowserType` | Real macOS Safari via `safaridriver` (W3C Classic WebDriver) |
| `ladybird` | `() => BrowserType` | Ladybird browser over W3C Classic WebDriver |
| `lightpanda` | `() => BrowserType` | Lightpanda headless browser over CDP |
| `bloodBrowser` | `() => BrowserType` | blood-browser, a headless browser over CDP |
| `devices` | `Record<string, DeviceDescriptor>` | Playwright device registry (`...devices['iPhone 15 Pro']`) |
| `request` | `{ newContext(options?) }` | Standalone HTTP `APIRequestContext` factory (`request.newContext(options?)`) |
| `selectors` | `{ register(name, script, options?), setTestIdAttribute(attributeName) }` | Custom selector engines (`selectors.register`) and default test ID attribute (`selectors.setTestIdAttribute`) |
| `_android` | `{ devices(opts?), setDefaultTimeout(timeout), connect(endpoint, opts?) }` | Real Android devices, emulators, Chrome, and WebViews over ADB |
| Install helpers | `installChromium()`, `installChromiumHeadlessShell()`, `installChromiumWithDeps()`, `installFirefox()`, `installMozFirefox()`, `installSystemDeps()`, `findInstalledChromium()`, `findInstalledFirefox()`, `findInstalledMozFirefox()`, `findInstalledHeadlessShell()`, `getBrowserCacheDir()` | Programmatic browser download and cache inspection |

### Core browser classes

Every class mirrors Playwright's async API while keeping selector resolution, auto-wait polling, and protocol I/O in Rust:

- **`BrowserType`**: `name()`, `launch(options?)`, `launchPersistentContext(userDataDir, options?)`, `launchServer(options?)`, `connect(wsEndpoint, options?)`, `connectOverCDP(endpointURL, options?)`, `executablePath()`
- **`Browser`**: `newContext(options?)`, `newPage(options?)`, `newPageWithUrl(url)`, `defaultContext()`, `contexts()`, `newBrowserCDPSession()`, `version()`, `userAgent()`, `browserType()`, `isConnected()`, `close(options?)` — plus EventEmitter methods (`on`, `once`, `off`, `addListener`, `removeListener`, `removeAllListeners`, `waitForEvent` for `'context' | 'disconnected'`)
- **`BrowserContext`**: `newPage()`, `pages()`, `serviceWorkers()` (Chromium only), `discoverPages()`, `cookies(urls?)`, `addCookies(cookies)`, `clearCookies(options?)`, `deleteCookie(name, domain?)`, `storageState(options?)`, `setStorageState(state)`, `route(url, handler, options?)`, `unroute(url, handler?)`, `routeFromHAR(har, options?)`, `routeWebSocket(url, handler)`, `addInitScript(script, arg?)`, `exposeFunction(name, fn)`, `exposeBinding(name, fn)`, `grantPermissions(perms, options?)`, `clearPermissions()`, `setGeolocation(geo)`, `setOffline(offline)`, `setUserAgent(userAgent)`, `setExtraHTTPHeaders(headers)`, `newCDPSession(page)`, `tracing`, `clock`, `request`, `close()` — plus EventEmitter (`'page'`, `'weberror'`, `'download'`, `'console'`, `'request'`, `'response'`, `'dialog'`, `'serviceworker'`, `'close'`, etc.)
- **`Page`**: `goto(url, options?)`, `reload()`, `goBack()`, `goForward()`, `setContent(html, options?)`, `url()`, `title()`, `content()`, `markdown(options?)`, `extract(spec, options?)`, `extractStructured(options?)` (see [Data tools](./data-tools.md)), `locator(selector, options?)`, `getByRole()`, `getByText()`, `getByLabel()`, `getByPlaceholder()`, `getByAltText()`, `getByTitle()`, `getByTestId()`, `frameLocator(selector)`, `mainFrame()`, `frames()`, `frame(selector)`, `evaluate(fn, arg?)`, `evaluateHandle(fn, arg?)`, `addScriptTag()`, `addStyleTag()`, `addInitScript()`, `route()`, `unroute()`, `routeFromHAR()`, `waitForEvent(event, optionsOrPredicate?)`, `waitForResponse()`, `waitForRequest()`, `waitForURL()`, `waitForLoadState()`, `waitForSelector()`, `waitForFunction()`, `screenshot(options?)`, `pdf(options?)`, `ariaSnapshot()`, `ariaSnapshotJSON()`, `emulateMedia(options?)`, `setViewportSize()`, `setDefaultTimeout()`, `setDefaultNavigationTimeout()`, `keyboard`, `mouse`, `touchscreen`, `clock`, `coverage`, `request`, `video()`, `checkAccessibility()`, `checkPageQuality()`, `takeHeapSnapshot()`, `pickLocator()`, `webmcp`, `close()` — plus full EventEmitter support
- **`Locator`**: `click()`, `dblclick()`, `tap()`, `hover()`, `fill()`, `pressSequentially()`, `press()`, `clear()`, `check()`, `uncheck()`, `setChecked()`, `selectOption()`, `setInputFiles()`, `focus()`, `blur()`, `dragTo()`, `scrollIntoViewIfNeeded()`, `textContent()`, `innerText()`, `innerHTML()`, `inputValue()`, `getAttribute()`, `isVisible()`, `isHidden()`, `isEnabled()`, `isDisabled()`, `isChecked()`, `isEditable()`, `count()`, `all()`, `allTextContents()`, `allInnerTexts()`, `boundingBox()`, `screenshot()`, `ariaSnapshot()`, `ariaSnapshotJSON()`, `evaluate()`, `evaluateAll()`, `filter()`, `and()`, `or()`, `first()`, `last()`, `nth()`, `locator()`, `getBy*()`, `frameLocator()`, `waitFor()`
- **`Frame` & `FrameLocator`**: full frame navigation, evaluation, locators, `waitForNavigation()`, `waitForFunction()`, `childFrames()`, `parentFrame()`, `frameElement()`
- **`Route`, `Request`, `Response`**: `route.fulfill()`, `route.continue()`, `route.fallback()`, `route.abort()`, `route.fetch()`, `route.request()`; `response.status()`, `response.headers()`, `response.text()`, `response.json()`, `response.body()`
- **Auxiliary classes**: `APIRequestContext`, `APIResponse`, `BrowserServer`, `CdpSession`, `Clock`, `Codegen`, `ConsoleMessage`, `Coverage`, `Credentials`, `Dialog`, `Disposable`, `Download`, `ElementHandle`, `FileChooser`, `HeapSnapshot`, `JsHandle`, `Keyboard`, `Mouse`, `Touchscreen`, `Tracing`, `Video`, `WebError`, `WebMCP`, `WebSocket`, `WebSocketRoute`, `WebStorage`, `Worker`

### Errors

A call that runs out of time rejects with an error whose `name` is `TimeoutError`, one whose page, context or browser closed with `TargetClosedError`, and one ended by its `signal` with `AbortError`, whose `cause` is the signal's reason. The classes are not exported, so compare the name:

```ts
try {
  await page.getByRole('button', { name: 'Save' }).click({ timeout: 1_000 });
} catch (error) {
  if (!(error instanceof Error) || error.name !== 'TimeoutError') throw error;
}
```

A call that needs something the browser does not have rejects with an error that has `feature`, `browser`, `why` and, where there is a way, `instead`. Ask before with [`browser.support()`](/concepts/backends#what-a-browser-can-do):

```ts
try {
  await page.pdf();
} catch (error) {
  if ((error as UnsupportedError).feature !== 'pdf') throw error;
}
```

### Android automation (`_android`)

Drive real Android devices and emulators over ADB without a Playwright server:

```ts title="scripts/android.ts"
import { _android } from '@ferridriver/node';

const [device] = await _android.devices();
console.log(device.model(), device.serial());

const context = await device.launchBrowser();
const page = await context.newPage();
await page.goto('https://example.com');
await device.screenshot({ path: 'android.png' });
await device.close();
```

`_android` exposes `devices(options?)` and `setDefaultTimeout(timeout)`. `_android.connect()` always rejects because Ferridriver does not speak the Playwright server protocol — reach remote devices via ADB with `_android.devices({ host, port })`.

`AndroidDevice` exposes `serial()`, `model()`, `setDefaultTimeout(timeout)`, `shell()`, `screenshot()`, `push()`, `installApk()`, `open()`, `webViews()`, `webView()`, `launchBrowser()`, `input` (`AndroidInput`), native UI Automator actions (`wait`, `tap`, `longTap`, `fill`, `press`, `drag`, `fling`, `scroll`, `swipe`, `pinchOpen`, `pinchClose`, `info`), and `on`/`waitForEvent` (`'webview' | 'close'`).

---

## `@ferridriver/test`

Imported by TypeScript and JavaScript specs executed with `ferridriver test`. Resolved natively inside the embedded QuickJS engine at runtime; the npm/extracted package supplies strict TypeScript declarations.

### Core exports

| Export | Description |
|--------|-------------|
| `test` | Test registrar (`test()`, `test.skip`, `test.fixme`, `test.fail`, `test.slow`, `test.only`, `test.each`, `test.describe`, `test.beforeAll`, `test.afterAll`, `test.beforeEach`, `test.afterEach`, `test.use`, `test.setTimeout`, `test.info`, `test.step`, `test.extend`) |
| `describe` | Shorthand for `test.describe` (`serial`, `parallel`, `skip`, `fixme`, `only`, `each`, `configure`) |
| `expect` | Auto-retrying locator/page/response assertions, Jest value matchers, `expect.soft`, `expect.poll`, `expect.configure`, `expect.extend`, and asymmetric matchers (`expect.any`, `expect.objectContaining`, `expect.stringMatching`, …) |
| `mergeTests(...tests)` | Compose multiple independent `test.extend(...)` fixture chains into a single typed `test` |
| `mergeExpects(...expects)` | Combine custom matchers from multiple `expect.extend(...)` chains into one `expect` |
| `defineConfig(...configs)` | Type-checked `ferridriver.config.ts` root config helper with left-to-right layer folding |
| `defineTestConfig(...configs)` | Type-checked `[test]` config helper with Playwright-style merging |
| `devices` | Vendored Playwright device registry (`devices['iPhone 15 Pro']`, `devices['Pixel 7']`, …) |
| `selectors` | Custom selector engines (`selectors.register`) and `selectors.setTestIdAttribute` |
| `chromium`, `firefox`, `webkit`, `safari`, `ladybird`, `lightpanda`, `bloodBrowser` | Secondary browser factories independent of the project's default backend |
| `request`, `_android`, `_baseTest`, `totp` | Session HTTP client, Android ADB namespace, root unextended `test`, and RFC 6238 TOTP generator for MFA logins |

### Built-in test fixtures

Every `test(title, async ({ ... }, testInfo) => {})` can destructure:

`page`, `context`, `request`, `browser`, `browserName`, `headless`, `isMobile`, `hasTouch`, `baseURL`, and `testInfo`.

### Composing fixtures and custom matchers

```ts title="tests/fixtures.ts"
import { test as base, expect as baseExpect, mergeTests, mergeExpects } from '@ferridriver/test';

const authTest = base.extend<{ adminToken: string }>({
  adminToken: async ({ request }, use) => {
    const res = await request.post('/api/login', { data: { role: 'admin' } });
    const { token } = await res.json();
    await use(token);
  },
});

export const test = mergeTests(authTest);
export const expect = mergeExpects(
  baseExpect.extend({
    toBeEven(received: number) {
      const pass = received % 2 === 0;
      return { pass, message: () => `expected ${received} to be even` };
    },
  }),
);
```

### Plain script tests (`@ferridriver/test/script`)

Files matched by `[test] scriptMatch` run as a single test whose body is the file's top-level code. Import `@ferridriver/test/script` (or include it in `tsconfig.json` `files`) to type the injected top-level globals: `page`, `context`, `browser`, `request`, `expect`, and `test`.

```ts title="scripts/smoke.ts"
/// <reference types="@ferridriver/test/script" />

await page.goto('https://example.com');
await expect(page.getByRole('heading')).toHaveText('Example Domain');
```

### BDD declarations (bundled with `@ferridriver/test`)

`@ferridriver/test` also ships `bdd.d.ts` and `cucumber.d.ts` typing the global and `@cucumber/cucumber` step/hook registrars (`Given`, `When`, `Then`, `And`, `But`, `defineStep`, `Before`, `After`, `BeforeAll`, `AfterAll`, `BeforeStep`, `AfterStep`, `bindSteps(test)`, `defineParameterType`, `setDefaultTimeout`, `setWorldConstructor`, `DataTable`, `World`, `Status`). See [BDD JavaScript/TypeScript API](/bdd/javascript-api).

---

## `@ferridriver/extension`

One function, `defineExtension`, and the types of what it takes. `ferridriver ext types` writes them into `node_modules` for an editor.

```ts title="extensions/acme.ts"
import { defineExtension } from '@ferridriver/extension';

export default defineExtension({
  name: 'acme',
  permissions: { page: 'control' },
  tools: {
    title: {
      description: 'The title of the page',
      run: async ({ page }) => page.title(),
    },
  },
});
```

What a function is called with follows from `permissions`: `page`, `run`, `secrets` and `sidecars` are only there when they were asked for. `ExtensionFixtures<{ ... }>` types the `fixtures` of a `test` module. See [Extensions](/scripting/extensions).
