# A driver for any browser

A design, for review. Nothing in it is built yet, apart from the measuring tools in `scripts/universal/` and
prototypes that were thrown away.

ferridriver drives seven browsers over five protocols. Which browser is on the other side is a closed enum that the
launcher, the pool, the configuration, the bindings, the CLI and the tests each match on, and what a browser cannot do
is found out when a call fails. This says how a browser becomes a description, so that the next one needs no code, and
one that nobody compiled in works from configuration.

## What is there, measured

At da64a762. The product is `BrowserKind` (seven variants) and the way to reach it `BackendKind` (six pairs of a
protocol and a transport).

| Knows a product by name | Where | Why |
|---|---|---|
| `BrowserKind` | 38 Rust files, 45 mentions in `browser_type.rs`, 33 in `state/launch.rs` | which backends fit, defaults, launch, names |
| Lightpanda, blood-browser, Ladybird | 44, 29 and 32 Rust files | discovery, launch, install, quirks |
| `CdpFlavor` | 14 places in `backend/cdp`, and `is_lightpanda()` in annotate, coverage and `Page` | differences on the wire |
| W3C names (`"chrome"`, `"safari"`) | `browser_type.rs`, `browser/mod.rs` of the config, `webdriver/capabilities.rs`, `web_mcp.rs`, `browser_dispatch.rs` | five separate tables between our names and theirs |
| Factories | Rust, Node, QuickJS (four lists in `native_modules.rs` alone), `index.d.ts` | `chromium()`, `lightpanda()`, `bloodBrowser()` |
| Test conditions | a list in `ferridriver-test-macros`, a second in `browser_host/conditions.rs` | `skip = "lightpanda"` |
| The end-to-end suite | 186 lines in `tests/e2e` | which assertions hold where |

Adding a variant to `BrowserKind` breaks seven exhaustive matches, which the compiler finds. The rest are `matches!`,
`if kind ==` and `_ =>` arms, which it does not: a new browser gets Chromium's or nobody's behaviour there in silence.

**A feature is refused in about 235 places with about 100 wordings.** The caller learns of it at one of four times:

1. before the browser starts, for headless, `ignoreDefaultArgs`, a launch proxy, some pairs of browser and backend;
2. when a context or page is opened, for its options, and then the page is gone;
3. at the call, which is the usual case, with `FerriError::Unsupported(String)`;
4. never. This is the common one in light browsers:

| End-to-end suite, 1,636 tests, two runs | pass | skipped | fail | of those that fail, refused |
|---|---|---|---|---|
| Chromium over a pipe | 1,626 | 10 | 0 | |
| Chromium over a WebSocket | 1,547 | 89 | 0 | |
| Firefox (Juggler) | 1,488 | 148 | 0 | |
| Firefox (BiDi) | 1,492, one flaky | 143 | 0 | |
| WebKit | 1,485 | 151 | 0 | |
| blood-browser 0.1.14 | 1,529 | 88 | 19 | 0 |
| Lightpanda 1.0.11 | 1,338, seven flaky | 138 | 153 | 37 |
| Ladybird 2026.53.1 | LADYBIRD_ROW |

So of 172 failures in the two light CDP browsers, 135 were a wrong answer, a timeout or some other error, and not
"this browser cannot".

**Other hosts come in by side doors.** `ConnectMode` has six variants, one of them `Device`; `DeviceTarget` answers a
`BrowserKind` and a `BackendKind` of its own; a grid is `ConnectMode::WebDriver` with a browser name as a string;
Android is recognised in the CDP backend by `"Android"` in the user agent, and there `isolated_contexts` stands in for
"has other files than this machine".

**What ferricheck uses.** The binary, not the library: `test`, `run`, `browser serve`, sessions and their protocol, a
generated config file, and the crates `ferridriver-types`, `-trace`, `-perf` and `-viewer`. It names browsers in
`browserName`, `--browser` and its own `BrowserName`. It has no use of `BrowserKind`. So the Rust API may change
freely, and the names of the browsers and the config keys it writes are the contract.

## What others do

| | What it does | Take | Avoid |
|---|---|---|---|
| Playwright | One `BrowserType` a product with small hooks (`defaultArgs`, `amendEnvironment`, `waitForReadyState`, `connectToTransport`); one registry entry an executable; expectation files for its BiDi browsers | launch as one flow with holes; the registry as data; recorded expectations | names as a union type; a missing feature is a plain `Error` at the call |
| Puppeteer | One API over CDP and BiDi; `UnsupportedOperation` thrown in 114 lines, most without a message; `TestExpectations.json` with a comment for each | a typed error; an expectation that says why | a throw in each stub, that nobody can ask about beforehand |
| Selenium | W3C capabilities, matched when the session is made; `SeleniumManager`, a trait of some thirty methods that every browser implements | asking what the session was given | a trait each browser fills with code |
| WebdriverIO | `envDetector.ts` turns capabilities into `isChrome`, `isMobile`, `isAppium` | | the whole approach: guesses from names, down to phone brands in a regular expression |
| Appium | A driver is a package whose manifest declares `automationName` and `platformNames`; the server matches on them | a manifest that is read without running the driver | code to load for each target |
| Cypress | `knownBrowsers`, a list of plain records with `family`, `binary`, `versionRegex` | `family`; discovery as data | a browser of the user's own is only ever one of a known family |
| Vitest | A provider declares `supportedBrowser` and `supportsParallelism` | flags that a scheduler reads before it starts | one flag for each concern, added when it hurts |
| WebDriver BiDi | `session.new` negotiates seven named capabilities and nothing about commands | read them once, at the start | hoping it will tell: a client learns that a command is missing by sending it |

None of them can say before a call whether a feature is there, and none lets a user describe a browser. Both are ours
to design.

## Three newcomers

Run in a VM of their own, without mounts, with digests checked: Obscura 0.3.0, Moli 1.1.38, and Servo 0.9.0, chosen
because it speaks Classic WebDriver alone and so tests the design where the other two do not. None of the three
sent anything out: no packet left the VM in 45 seconds after the start, or while reading a page of the VM's own.

| | Obscura | Moli | Servo |
|---|---|---|---|
| Protocols | CDP | CDP, Classic, BiDi, on one port | Classic. A session with `webSocketUrl` is refused |
| Reached by | WebSocket; `OBSCURA_CDP_TOKEN` is then required as a bearer token | `--remote-debugging-pipe`, as Chrome, or a port | port |
| Ready when | `--ready-file` appears, with port and path in JSON | the port listens; the address is in its log | `/status` answers |
| Ends | ignores `Browser.close`: must be killed | `Browser.close` | lives on after the session: must be killed |
| Contexts | many on a connection, isolated | many on a connection, isolated | one session, no contexts |
| New targets | run at once, though asked to wait | wait, as in Chrome | |
| Calls itself | `Chrome/143.0.0.0` on Windows, and nothing else | the same, beside a `moliVersion` | `servo` |
| Pictures | PNG, JPEG and WebP, PDF | only with `--lazy`; no WebP | PNG; `print` is not there |
| Says yes and does nothing | `setTimezoneOverride`: the page keeps its zone. CPU throttling and `Performance.getMetrics` answer with an empty result | `getMetrics` has no metrics | |
| Says no | network conditions, tracing | CPU throttling; layout and mouse input without `--lazy` | |

NEWCOMER_SUITE

Four lessons, and the design rests on them:

- **An answer proves nothing.** Obscura accepts a time zone it does not apply, as Lightpanda does. Probing commands at
  the start would call that supported. Only an effect in a page shows it, and that is what a test suite is for.
- **A browser cannot always be recognised.** Obscura says it is Chrome on Windows. Attached to by address, it is
  Chromium to us unless the caller names it.
- **What a browser can do depends on how it was started.** Moli without `--lazy` has invented geometry and no pictures.
  The arguments and the capabilities belong in one description.
- **A port is a risk that a pipe is not.** `scripts/universal/control-port.py` tries a control port the way a page can:
  with a stranger's `Origin`, a name that resolves to this machine, a `text/plain` POST. Every browser we drive over a
  port refuses all three today. Our own `browser serve` with a fixed path did not.

## The design

Four things that are mixed today, each with one owner:

| | Is | Lives in |
|---|---|---|
| Product | which browser: data | `ferridriver-product`, a new crate with no dependency but serde |
| Protocol | how it is spoken to: code | `backend/*`, as today |
| Host | where it runs | `host/*` in core |
| Session | what this one connection can do | core; made at the start from the other three |

A protocol asks the session what holds, and never which product it is.

### Product

```rust
/// A browser, as a handle: `Copy`, compared by address.
#[derive(Clone, Copy)]
pub struct Product(&'static Description);

pub struct Description {
  pub name: Text,                       // "blood-browser"; Text is Cow<'static, str>
  pub title: Text,                      // "blood-browser", "Google Chrome"
  pub aliases: List<Text>,              // what W3C capabilities and CLIs call it: "chrome", "MicrosoftEdge"
  pub family: Family,                   // Chromium | Gecko | WebKit | Own: what parity is measured against
  pub routes: List<Route>,              // the ways to drive it, best first
  pub channels: List<Channel>,          // msedge, moz-firefox, chromium-headless-shell
  pub find: Find,                       // variables, names on PATH, places, our cache, Playwright's
  pub release: Option<Release>,         // where `install` gets the newest one, with its digest
  pub told_by: List<Tell>,              // how a running one is recognised, if it can be
  pub lacks: List<Lack>,
  pub deviations: Deviations,
}

/// One way to drive it: a protocol over a link, and how it is started for that.
pub struct Route {
  pub protocol: Protocol,               // Cdp | Juggler | WebKit | Bidi | WebDriver
  pub link: Link,                       // Pipe | Socket { ready: Ready, token: Option<Text> } | Http
  pub launch: Launch,
}

pub struct Launch {
  pub args: List<Text>,                 // with {port}, {profile}, {proxy}, {width}, {height}
  pub headless: Mode,                   // Only | Never | Args(..)
  pub headed_args: List<Text>,
  pub profile: Profile,                 // Args(..) | None
  pub proxy: Proxy,                     // Args(..) | Capability | None
  pub env: List<(Text, Text)>,          // telemetry off
  pub ends_by: Ends,                    // Command | Kill
  pub takes_args: bool,
  pub hook: Option<Hook>,               // what data cannot say, below
}
```

`Description` is a constant for a browser we ship, and is made from configuration for any other: one type, so a
configured browser is not a second path. A handle made at run time is leaked once for each distinct description and
found again by its content, which keeps `BrowserType` and `Product` `Copy` and bounds what a long-lived server holds by
the number of different descriptions it has read.

`Hook` is a closed enum of code that prepares a launch: `ChromiumSwitches` (Playwright's list and the merging of
feature switches), `FirefoxProfile` (preferences, locks), `WebKitBuild`, `SafariDriver` (its advice), `LadybirdDriver` (finding the service).
It is the one place where a product still has code, and a configured browser may name `chromium-switches` alone.

Chrome, Edge and the headless shell stay channels of `chromium`, as in Playwright. A `Channel` has its own `find`,
may pick a route (`moz-firefox` picks BiDi, which replaces `for_channel` and `without_juggler`) and may add to `lacks`
(the headless shell has no window and loads no extension).

`BackendKind` goes: it is `Route { protocol, link }`. In configuration that is `protocol` and `transport`, which exist
already; the joined names `cdp-pipe` and `cdp-ws` go with it.

### Capability

```rust
/// What a caller can ask of a browser. The names are the public ones.
#[repr(u8)]
pub enum Feature { IsolatedContexts, Dialogs, Downloads, Route, /* about 60 */ }

/// A set of them: a u128.
pub struct Features(u128);

pub struct Lack {
  pub feature: Feature,
  pub why: Text,                        // "its pages always see the light scheme"
  pub instead: Option<Text>,            // "launch it with args [\"--timezone\", \"<zone>\"]"
}

pub enum Support { Yes, Unverified, No(&'static Lack) }
```

A feature is what a caller asks for, at the grain at which browsers differ: `screenshot`, `screenshot.fullPage`,
`screenshot.omitBackground`; `media.colorScheme`, `media.print`; `throttle.cpu`, `throttle.network`; `launch.proxy`,
`launch.args`. The first list comes from the hundred wordings there are now, which fold into about sixty names.

**Declared.** Each protocol has a constant set of what its code does. A product states only what it lacks, so
describing a browser that speaks CDP well is short. A host takes away what a phone or a grid cannot do.

**Settled once**, when the browser has answered its first message:

```
session.features = protocol.does() - product.lacks - channel.lacks - host.lacks - refused by negotiation
```

Negotiation is what the start already tells and no more: the version, W3C capabilities (`setWindowRect`,
`webSocketUrl`), whether BiDi has user contexts. No command is sent to find out, since an answer proves nothing.

**Seen before the call.** From the product alone, without a browser, and from a live one, which knows more:

```ts
chromium().supports('pdf')                     // true
browser.supports('route')                      // false in Safari
browser.support('timezone')                    // { state: 'no', reason: '...', instead: '...' }
```

`ferridriver doctor` lists it, `ferridriver browsers` shows the table, and the MCP server puts it in what `connect`
and `page(action='instances')` answer, so a model picks another way before it fails.

**Turned into an error in one place.** The entry of each call in `AnyPage`, `AnyBrowser` and the context asks:

```rust
pub async fn pdf(&self, options: PdfOptions) -> Result<Vec<u8>> {
  self.require(Feature::Pdf)?;
  page_dispatch!(self, pdf(options))
}
```

```rust
FerriError::Unsupported { browser: String, feature: Feature, why: String, instead: Option<String> }
// page.pdf: Lightpanda has no pdf: it draws nothing. Use Chromium.
```

The 31 refusals in `any_page.rs`, the `unavailable!` stubs of Classic WebDriver and the rest of the 235 are deleted as
each feature moves. A backend that never does something has no stub for it: the arm of the dispatch is the refusal. Launch
options are features too, so they are refused before a process starts.

A browser can still answer "no such command" to something it was said to do. `Refusal::Unknown` reads that today; it
becomes the same error, and the session takes the feature out of its set, so the next caller is told at once and
`supports` says so.

A feature with a value a browser is stuck at (Lightpanda's pages always see the light scheme) is lacking, with one
rule: asking for the value it has anyway is no error. The `Lack` carries it (`always: Some("light")`).

### Deviation

What a caller does not see: the feature is there, and the wire differs.

```rust
pub struct Deviations(u64);             // a set of these:
```

| Deviation | Today | Who has it |
|---|---|---|
| `TargetsNotPaused`: a new target runs before we ask | `popups.rs` | Lightpanda, Obscura |
| `ContextPerConnection`, with target ids of its own | `connections.rs` | Lightpanda |
| `FragmentsInPatterns`: patterns are held against addresses with their `#fragment` | `matches_fragments` | Lightpanda, blood-browser |
| `EmptyClearsMedia` | `clears_media_by_empty_value` | blood-browser |
| `CrashesUnasked`: do not wait for `Inspector.enable` | `reports_crashes_unasked` | blood-browser |
| `NoCrashEvents` | `browser/mod.rs` | Lightpanda |
| `FrameNamesMissing` | `page_eval.rs`, `Page::has_unheard_frames` | Lightpanda |
| `ScreenshotsPngOnly`, `ScreenshotsNoWebp`: we convert | `page_capture.rs` | Lightpanda; Moli |
| `NoWindow` | `maximize_window`, `fit_window` | Lightpanda, Android |
| `CookieHeaderCut` | `InterceptedRequest::fetch` | Lightpanda |
| `PromptBlocksCommands`, `CurrentWindowOnly` | `webdriver/*` | Classic drivers |

A deviation has a sentence and a test that shows it, in `docs/backend-quirks.md` and the suite. When the test
passes without the workaround, the suite says that the deviation can go. One that ended with a version of the browser,
like the encoding of WebMCP input before Chromium 155, has a `until`, compared with the version that is read anyway.

### Session and dispatch

```rust
pub struct Session {
  pub product: Product,
  pub protocol: Protocol,
  pub version: Arc<str>,
  features: AtomicU64Pair,              // read with Relaxed; written when a browser disowns one
  pub deviations: Deviations,           // copied into each page, where CdpFlavor is now
}
```

Enum dispatch stays. The check is a load and a test of one bit.

DISPATCH_NUMBERS

### Host

```rust
pub enum Host {
  Here(Process),                        // started by us
  At(Endpoint),                         // an address, its headers, its timeout; `DevToolsActivePort` is one way to find it
  Android(AndroidOptions),              // Chrome or a WebView of an app, over adb
  IosSimulator(IosOptions),             // Safari, by Appium
  Grid(Grid),                           // a W3C endpoint with capabilities: Selenium, Appium, safaridriver elsewhere
}
```

It replaces `ConnectMode` and `DeviceTarget`. A host says how to get a link, which features it takes away
(Android: isolated contexts, windows; a simulator: wheel, resizing), whether paths here mean the same there, and what
ends with the session. `isolated_contexts` stops standing in for "has other files".

A container is a process with another command in front of it, and needs no variant.

A link over a port is the weakest part, so the order of preference is a pipe, then a socket with a token, then a
bare port. `control-port.py` is part of the first level of conformance: a browser that a page can take over is not
given a level, and is driven over a pipe or not at all.

### Recognising a browser that is running

`At` and `Grid` answer a product: the one the caller named, else the first whose `told_by` fits what the browser said
(`revision` starts with `blood-browser `; `moliVersion` is there; W3C `browserName` is an alias), else the family that the
protocol suggests, marked unverified. One function, in place of the five tables. Obscura must be named:
`browserType('obscura').connect(url)`.

### Code in the page

The selector engine is 199 KB and is put into every document twice, which costs a light browser more than the
navigation itself: 5.0 of 5.5 ms in blood-browser. That is being changed now, apart from this. What the design
asks of the result:

- The page-side code is in parts (selectors, input, accessibility, reading, recording), each installed in a document
  by the first call that needs it. `ENGINE_MISSING` and `Refusal::NoDocument` already tell a call that it has to.
- A part that must be there before the page's own scripts says so. Only `addInitScript`, bindings and mocks do.
- What a browser does itself is a feature like any other: `native.markdown` (Lightpanda and Obscura have
  `LP.getMarkdown`), `native.accessibilityTree`. The reader asks `session.has(..)` and takes that way when it is
  there **and** the corpus of `just data-score` shows that it reads as well. It is never the only way.

### A browser from configuration

```toml
# ferridriver.toml
[browser.products.moli]
protocol = "cdp"
transport = "pipe"
executable = "moli"                     # on PATH, or a path; "$MOLI_PATH" reads a variable
args = ["serve", "--lazy", "--resource", "--remote-debugging-pipe"]
profileArgs = ["--profile-dir", "{profile}"]
proxyArgs = ["--http-proxy", "{proxy}"]
headless = "only"
deviations = ["screenshotsNoWebp"]

[browser.products.moli.lacks]
"throttle.cpu" = "Moli has no CPU throttling"

[[test.projects]]
name = "moli"
[test.projects.use]
browserName = "moli"
```

For a socket: `transport = "ws"`, `ready` one of `{ http = "/json/version" }`, `{ file = "{dir}/ready" }` or
`{ stderr = "listening on (ws://\\S+)" }`, and `token = "OBSCURA_CDP_TOKEN"`, a variable that gets a secret for each launch,
which is then sent as `Authorization: Bearer`.

From then on the name works wherever a browser is named: `--browser moli`, `browserName`, `[browser] browser`, MCP
`connect`, `browserType('moli')`, a worker's job, `fetch`. The names are resolved after the layers of the configuration
are merged, so the order of the files does not matter. An unknown feature, deviation or placeholder is an
error with the nearest name. A name we ship cannot be redefined; `extends = "chromium"` starts from one of ours, for a
build of one's own.

Everything its protocol does and it does not lack is `unverified`: `supports` is true, and `support` says
that nobody has checked. `ferridriver browsers check moli` runs the conformance suite and tells the level, what to
add to `lacks`, and what is listed there without need. It writes nothing to the configuration.

This gives a config file no new power: it can name programs already (`webServer`, `instanceArgsCommand`,
`executablePath`). A page or a script cannot add a product.

### Finding and installing

`Find` and `Release` are data, read by one finder and one installer. `ferridriver install <name>` takes the newest
release and checks its digest, for everything that has a `release`: GitHub assets (Lightpanda, blood-browser, Obscura, Moli,
Servo), Playwright's builds, Chrome for Testing, Mozilla's and Ladybird's lists. Android and iOS stay installers of
their own, since they install more than a browser. A configured browser has no `release`: its program is
there already.

## Conformance

The suite is the end-to-end suite that exists. Each test says what it needs, in place of naming browsers:

```ts
test('prints a page', { needs: ['pdf'] }, async ({ page }) => { ... });
```

A test whose needs a browser lacks is not run: it is reported as `not offered`, apart from `skipped`. The 186 lines that name a browser in
`tests/e2e` become needs, or a deviation that the test documents. In a run, for each browser:

- a feature is **yes** when every test that needs it passes, **partly** with the count when some do, **no** when lacking;
- a test that fails without a lack to explain it is a failure: the description claims too much;
- `browsers check` also runs what is lacking, and reports what passes: the description claims too little;
- every lack is asked for once, and must be refused with the typed error, before anything is sent.

| Level | A browser has it when all tests pass that need only |
|---|---|
| 1 Reads | navigation, history, evaluate, frames, content, locators, and the control port is closed |
| 2 Interacts | mouse, keyboard, file inputs, dialogs, popups, isolated contexts, init scripts, bindings, console |
| 3 Network and state | requests, bodies, routing, headers, proxy, cookies, storage, downloads, permissions, workers |
| 4 Pictures and media | screenshots, viewport, device scale, media, time zone, locale, video |
| 5 Parity | everything that Playwright has in the browser's family |

A level needs those below it. The features beyond Playwright's core (coverage, heap, raw sessions, tracing) are listed beside
the level and do not count for it.

`baseline.py results` writes one JSON for each browser by the name of the test. A generator turns those files into
`site/docs/concepts/support.md` and the level of each product (`levels.json`, compiled into `ferridriver-product`), in the way the reference docs
are generated, and CI fails when either is out of date. Nobody writes a level by hand. The table names the version of
the browser, the system and the date. CI holds Chromium, Firefox twice and WebKit to level 5 on every change and the
others to their recorded level once a day.

## The targets, on paper

| Target | Product, route | Host | Lacks, beyond its protocol | Deviations | New core code |
|---|---|---|---|---|---|
| Chrome, Chromium | `chromium`, CDP by pipe; hook for the switches | here | | | none |
| Chromium shell | channel `chromium-headless-shell` | here | a window, extensions | | none |
| Edge | channel `msedge` | here | | | none |
| Firefox of Playwright | `firefox`, Juggler by pipe | here | pdf, heap, coverage | | none |
| Firefox of Mozilla | channel `moz-firefox`, BiDi | here | what BiDi lacks | | none |
| WebKit | `webkit`, its own by pipe | here | pdf, coverage, heap | | none |
| Safari | `safari`, Classic | here | headless, parallel sessions, all that needs events | | none |
| Ladybird | `ladybird`, BiDi, then Classic; hook | here | launch arguments, proxy, isolated contexts | | none |
| Lightpanda | `lightpanda`, CDP by socket | here | window, video, throttling, media, coverage, time zone (at launch) | seven of the table | none |
| blood-browser | `blood-browser`, CDP by pipe | here | input composition | three | none |
| Obscura | `obscura`, CDP by socket with a token; ends by kill | here | throttling, tracing, time zone (at launch), window | `TargetsNotPaused` | OBSCURA_CODE |
| Moli | `moli`, CDP by pipe | here | CPU throttling, window | `ScreenshotsNoWebp` | MOLI_CODE |
| Servo | `servo`, Classic; ends by kill | here | as Safari, and print | | a launcher for Classic that is not Safari's: `Ready::Http("/status")` |
| Chrome on Android | `chromium`, CDP | Android | isolated contexts, windows (host) | | none |
| Android WebView | `chromium`, CDP, on an app's socket | Android | the same, and new pages | | none |
| Safari on iOS | `safari`, Classic by Appium | simulator | wheel, resizing, contexts (host) | | none |
| Selenium grid | told by `browserName`; BiDi if offered, else Classic | grid | what the capabilities say | | none |
| Unknown | from configuration, or the family its protocol suggests | any | as declared | as declared | none |

Obscura is the plain build with rendering, never a stealth one: the description names the asset, and `--stealth` is not
among its arguments.

`fetch`: any product can be asked for with `--browser` today, and that stays. What is added is a wish in place of a
name: `--browser light` takes the first installed product with level 1 in the order `blood-browser`, `obscura`, `moli`, `lightpanda`, and says on stderr
which one. `[fetch] browser` sets it. A page that needs more (`Unsupported`, or a page that stays empty while its
scripts failed) is read again in Chromium when `--fallback` is given. The default stays Chromium: the light ones read untrusted
pages without its sandbox.

FETCH_NUMBERS

What is on top of a light browser's own command is ours, and the work on the core comes first.

## Bindings and tests

| Where | Today | Then |
|---|---|---|
| Rust | `BrowserKind`, `BackendKind`, `BrowserType::of(kind)` | `Product`, `Protocol`, `BrowserType::named("moli")?`; `chromium()` and the others stay |
| TypeScript | `BrowserName` of seven strings; `lightpanda`, `bloodBrowser` | the same strings and any other (`BrowserName \| (string & {})`); `browserType(name)`; `browser.supports`; the factories of what we ship stay |
| Node | the same | the same, from one list that is generated |
| MCP | `browser` is an enum in the schema | the enum is made at start from what is known then, configured ones included; `connect` answers with level and lacks |
| CLI | a fixed list | `ferridriver browsers [check NAME]`, and errors that list what is known |
| Test conditions | names, in two lists | `skip = "lightpanda"` for ours, `skip = "browser:moli"` for any, `needs = "pdf"` for a feature; both lists from `ferridriver-product` |
| JavaScript errors | a message | `error.feature`, `error.browser`, `error.instead` as well |

A test in `ferridriver-gate` fails when a product is named in Rust outside `ferridriver-product`, a hook or its tests. It
starts with the list of files that do today, and the list may only get shorter.

## Steps

Each lands on main by itself with the whole gate green, `baseline.py compare` without a lost test and `baseline.py
speed --against` the build before it without "slower". What a step replaces goes in that step.

| | Step | Deleted in it |
|---|---|---|
| 0 | This tooling; the baseline again, once the work on the core has landed; the gate for names with its list | |
| 1 | `ferridriver-product` with `Feature`; the sets of the protocols; `require`; the typed error; `supports` in every layer; doctor | the 235 refusals, `unavailable!`, `chromium_only`, `supports_isolated_contexts` |
| 2 | `needs` in the suite and in both macros; results by feature | names in `tests/e2e`, `hasChromiumFeatures`, the two lists of conditions |
| 3 | `Deviations` | `CdpFlavor`, every `is_lightpanda` |
| 4 | `Product` with names, aliases, channels, `find`, `release` | `BrowserKind`, the five tables, the `detect_*` functions, the installers for GitHub |
| 5 | `Route` and `Launch`: one launcher with hooks | `BackendKind`, `launch_with_own_launcher`, `lightpanda.rs` as a launcher, `BrowserSelection` |
| 6 | `Host` | `ConnectMode`, `DeviceTarget`, `is_appium_chrome` in `BrowserType` |
| 7 | `[browser.products]`, `browserType(name)`, `browsers check` | |
| 8 | Levels, the generated table | the tables in `backends.mdx` |
| 9 | Obscura, Moli and Servo as descriptions; `--browser light` | |

This is the order asked for: capabilities, deviations, products, hosts, configuration. Step 2 comes early since it is what
shows that step 1 tells the truth. If step 9 needs more than a new deviation in core, the design is wrong and
is mended first.

Each of steps 1 and 5 is too large for one commit. Step 1 goes feature by feature, over a `require` that begins with
all bits set. Step 5 goes product by product, in the order Lightpanda, blood-browser, Chromium, WebKit, Firefox twice,
Ladybird, Safari.

## What breaks

- Rust: `BrowserKind`, `BackendKind`, `BrowserSelection`, `ConnectMode`, `DeviceTarget` and
  `FerriError::Unsupported(String)` are gone or have another shape.
- Configuration: `backend = "cdp-pipe"` and `"cdp-ws"` become `protocol = "cdp"` with `transport`; the key `backend`
  becomes `protocol`. The error for the old spelling says the new one.
- The message of a refusal changes everywhere. A test that matches on the wording must match `error.feature`.
- Some calls that failed late or did nothing are refused at once.
- `skip = "chromium"` stays. `test.skip(browserName === ...)` stays, and in a configured browser gets its name.
- Playwright's API does not change.

## Risks

- **A set that lies.** A description that claims too much is as bad as today, with more confidence. The suite runs
  against it, and a configured browser stays `unverified` until it has.
- **Too many features, or too few.** Sixty names are many. The rule: split one only when two browsers we drive differ
  inside it.
- **Other sessions in the same files.** Steps 3 to 6 touch `state/launch.rs` and `backend/cdp`. Nobody else may work
  there meanwhile.
- **Things easily lost**, which the tests beside them hold: `ContextPages` reads a context's options without the lock
  of the state, and Chrome's pause pattern is made from the glob's `resolved` form.
- **Light browsers move weekly.** The recorded level is of a version. The daily run shows a change either way.
- **The machine.** Numbers from two runs differ by more than any step will cost. That is why `speed` measures both
  builds in turns.

## Turned down

- **A trait object for each browser**, as Selenium and Playwright have it. It invites code for each product, which is
  what this removes, and a configured browser cannot implement one.
- **Probing at the start.** Costs a round trip for each command, and Obscura and Lightpanda show that the answer means
  nothing.
- **Descriptions of our own browsers in TOML.** One format for all is attractive, but a typing error would show at
  run time and not when we compile.
- **`Arc<Description>`** in place of a leaked one. It makes `BrowserType` stop being `Copy`, which every
  `chromium().launch()` in Rust relies on, to free a few hundred bytes.
- **Names in a hash set** in place of a bit set. NAMES_NUMBER
- **A plugin that is loaded** for a new protocol. Nobody has asked for a sixth protocol, and all the newcomers speak
  one of the five.
- **Checking a feature inside each backend.** That is today's state: it is asked late, and each one words it anew.
</content>
</invoke>
<invoke name="Bash">
<parameter name="command">U=/private/tmp/claude-501/-Users-sashoush-Workspace-ferricheck/617806b6-b8d8-444f-8f2f-d738bdaeaad7/tasks; cut -c1-250 $U/bhou04fb8.output | tail -30; cat $U/bg3tb339q.output | cut -c1-300; cat $U/br9dnwm8k.output | tail -50; tail -2 $U/bvuz8n8ru.output