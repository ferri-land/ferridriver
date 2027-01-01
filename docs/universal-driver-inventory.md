# What knows a browser by name today

The list behind [`universal-driver.md`](./universal-driver.md): every place that names or matches a product, branches on
one inside a protocol, refuses a feature, or treats a kind of host apart. Paths are below `crates/`; a path without a
crate is below `crates/ferridriver/src/`. Line numbers are those of the commit that added this file, and the migration deletes
the file with its last step.

## Products

`BrowserKind` is in 38 Rust files, `BackendKind` in 56.

| Where | What it does with the product | Becomes |
|---|---|---|
| `options/launch.rs`:43-130 | the enum, its names, `ALL`, headless only, the default backend | `Description.name`, `aliases`, `launch.headless`, the first `Route` |
| `options/launch.rs`:135-215 | `BrowserSelection`: which backends fit which browser; `for_channel` (`moz-*`), `without_juggler` | `Product::route(protocol, link)`; `Channel.route` |
| `options/launch.rs`:518 | `LaunchPlan::from_public`: extensions for Chromium alone, Safari is headed | `launch.extensions`, `launch.headless` as features |
| `browser_type.rs`:73-134 | one factory for each product | stays for shipped products, each a line over `Product::named` |
| `browser_type.rs`:159-162 | the product a backend suggests | `Protocol::usual_product()`, for something not recognised |
| `browser_type.rs`:188-205 | `executablePath` for each product | `find::locate(product, channel)` |
| `browser_type.rs`:267-316 | `connect`: who takes a WebSocket, W3C names, who speaks BiDi there | `product.routes` and `aliases` |
| `browser_type.rs`:366 | `connectOverCDP` for Chromium and blood-browser | any product with a CDP route |
| `browser_type.rs`:403,414 | contexts on a phone are Chromium's | `Host::Android` names its product |
| `state/launch.rs`:43-75 | which pairs start | a missing route, with the reason of the lack |
| `state/launch.rs`:782 | which live browser takes an extension | `launch.extensions` |
| `state/launch.rs`:1090 | who takes `caCerts` | `launch.caCerts` |
| `state/launch.rs`:1134 | attaching always means Chromium | the product named by the caller, or recognised |
| `state/launch.rs`:1206,1241,1298,1328-1335 | headless and window size, by product | `Mode`, and `{width}`, `{height}` in `headed_args` |
| `state/launch.rs`:1467-1593 | one launcher for each product | one launcher over `Launch`, with hooks |
| `state/launch.rs`:1615-1630 | finding the program | `find::locate` |
| `state/mod.rs`:1046 | `engine_name` | `Product::name` |
| `state/webdriver.rs`:37-70 | starting Safari, Ladybird, stock Firefox | routes; hooks `SafariDriver`, `LadybirdDriver`, `FirefoxProfile` |
| `state/webdriver.rs`:114-167 | default names for a grid | `Grid.browser_name` is asked for by the caller, or the product's first alias |
| `state/discover.rs`:411-487 | Chromium, Chrome, Edge | `Find` of the product and of its channels |
| `state/discover.rs`:664,698,714 | `detect_ladybird`, `detect_lightpanda`, `detect_blood_browser` | `Find` |
| `state/discover.rs`:745-862 | Firefox channels | `Find` of the channels |
| `state/discover.rs`:183-290 | Chromium's switches | the `ChromiumSwitches` hook, moved as it is |
| `device.rs`:14,15,22,23 | the product and backend of a phone | `Host::Android`, `Host::IosSimulator` |
| `browser_server.rs`:189-197 | who can be served | `launch.server` |
| `pool.rs`:84,136,153 | the default; Chromium's SPKI switch | the default product; `Launch.ca_certs` |
| `web_mcp.rs`:500 | `chrome` or `chromium` | `webMcp` as a feature |
| `browser.rs`:543,1363,1423,1528; `context/popups.rs`:211 | Chromium only calls | features |
| `ferridriver-config/src/browser/mod.rs`:235 | Safari is headed | `launch.headless` |
| `ferridriver-config/src/browser/mod.rs`:789-843 | W3C names; who can be found running | `aliases`, `told_by` |
| `ferridriver-config/src/mcp.rs`:298 | Chromium by default | `Product::DEFAULT` |
| `ferridriver-config/src/test/browser_opts.rs`:686,722,851 | a list of four browsers | every known product |
| `ferridriver-mcp/src/params.rs`:566 | the enum of the schema | the names known at the start |
| `ferridriver-mcp/src/server/mod.rs`:168-170 | the product a backend suggests | `Protocol::usual_product()` |
| `ferridriver-mcp/src/tools/navigation.rs`:496-522 | names in answers and advice | `Product::title`, `Support` |
| `ferridriver-mcp/src/tools/annotate.rs`:275,346,383 | Lightpanda draws nothing; a headless only browser is replaced | `screenshot`, `launch.headed` |
| `ferridriver-cli/src/commands/annotate.rs`:214-446 | Chromium as the fallback | the same two features |
| `ferridriver-cli/src/commands/config/doctor.rs`:325-341 | the finders once more | `find::locate`; the features beside it |
| `ferridriver-cli/src/commands/session.rs`:116-124; `commands/fetch/mod.rs`:301; `commands/worker/wire.rs`:313-331 | defaults and pairs | `Product::route` |
| `ferridriver-cli/src/commands/install.rs`:26-99; `ferridriver-cli/src/error.rs`:164 | what can be installed | products with a `release` |
| `ferridriver-session/src/browser_dispatch.rs`:255-284 | our name from what the browser says | `Product::recognise` |
| `ferridriver-script/src/native_modules.rs`:568,621,667,693; `suite.rs`:103; `bindings/browser_type.rs`:450-470 | factories, four lists | one generated list |
| `ferridriver-node/src/lib.rs`:63, `browser_type.rs` | factories | the same list |
| `ferridriver-test/src/browser_host/conditions.rs`:13-15; `ferridriver-test-macros/src/condition.rs`:15-41 | names a test may skip on | `Product::ALL`, and `needs` |
| `ferridriver-test/src/browser_host/mod.rs`:332 | Safari runs one at a time | `parallelSessions` |
| `ferridriver-install/src/github.rs`, `ladybird.rs`, `lib.rs` | an installer for each | `Release` and one installer |
| `ferridriver-fixtures/src/bin/runtime_probe/lifecycle.rs`:231; `persistent_profile.rs`:86 | the pairs a probe starts | product and route by name |
| `tests/e2e`, 199 lines | which assertions hold where | `needs` |

## Protocols that branch on a product

| Where | Today | Becomes |
|---|---|---|
| `backend/cdp/mod.rs`:239-266 | `CdpFlavor` and its predicates | `Deviations`, deleted |
| `backend/cdp/browser/mod.rs`:356-378 | `Server::of`: blood-browser by its revision, headed when not `HeadlessChrome`, `"Android"` in the user agent means one context | `Product::recognise`; the host knows a phone; the headed mode comes from the launch, and from the user agent when attached |
| `backend/cdp/browser/mod.rs`:413,990 | no touch emulation | `input.touch` lacking |
| `backend/cdp/browser/mod.rs`:495-512 | which domains are enabled | features of those domains; `CrashesUnasked` |
| `backend/cdp/browser/launch.rs`:154-171 | Lightpanda: no flush at the end, a connection for each context | `Ends::Kill`, `ContextPerConnection` |
| `backend/cdp/browser/popups.rs`:16,292 | the placeholder target id | `TargetsNotPaused`, without the constant |
| `backend/cdp/page_capture.rs`:89 | PNG, converted by us | `JpegByUs`, `WebpByUs` |
| `backend/cdp/page_emulation.rs`:22-40,652 | the media Lightpanda is stuck at | lacks with `always` |
| `backend/cdp/page_emulation.rs`:262,388 | time zone, network conditions | lacks |
| `backend/cdp/page_emulation.rs`:472,488 | no window | `window` lacking |
| `backend/cdp/page_eval.rs`:587; `page/navigation.rs`:160-172 | frame names never arrive | `FrameNamesMissing` |
| `backend/cdp/page_interception.rs`:389 | patterns see the fragment | `FragmentsInPatterns` |
| `backend/cdp/settings.rs`:84-119 | an empty value clears | `EmptyClearsMedia` |
| `backend/any_page.rs`:425,1681 | `is_lightpanda`; events of a raw session come on the page's | deleted; `SharedSessionEvents` |
| `coverage.rs`:275,426; `ferridriver-annotate/src/resolver/mod.rs`:137, `bridge.rs`:41 | Lightpanda refused | `coverage`, `session.cdp`, `screenshot` |
| `backend/cdp/lightpanda.rs` | a launcher of its own | a description: its conditions are `When::ProfileHas` and `When::Unless` |
| `backend/webdriver/capabilities.rs`:42-88 | Safari on a desktop, Chrome by Appium, XCUITest | host, and `NativeInput`, `CurrentWindowOnly` |
| `backend/webdriver/negotiation.rs`:41,52 | names while a session is made | `aliases` |
| `backend/webdriver/launcher.rs`:26-135 | safaridriver, Ladybird's service | routes with a `Ready::Http`, two hooks |
| `backend/webdriver/page.rs`:102 | an address typed into Safari's bar | `DataUrlsByHand`, set by `Host::IosSimulator` |
| `backend/webdriver/browser.rs`:51,68,426; `webdriver/android.rs`:26 | Safari's windows; Chrome on a phone | `CurrentWindowOnly`; the host |
| `backend/bidi/session.rs`:241 | Safari gets a list of events of its own | `EventsByName`: subscribed one by one |
| `backend/bidi/session.rs`:381-392; `bidi/browser.rs`:213 | Firefox's own window, through its privileged scripts | `PrivilegedScripts` |
| `backend/webkit/page/mod.rs`:107 | `"Android"` in an emulated user agent | stays: it is about what is emulated, not about who is there |

These branch on a protocol where they mean a property, and become that property: `selectors/mod.rs`:172 (the family of
the engine), `options/context.rs`:507,548 (how a proxy is spelled and whether it needs our relay: `Launch.proxy`),
`context/mod.rs`:678 and `state/sessions.rs`:905 (a window for each page, no size), `context/mod.rs`:961 (`contexts`),
`frame/eval.rs`:305 and `web_mcp.rs`:397 (`OneCommandAtATime`), `page/navigation.rs`:59 (Juggler's wording, which moves
to `backend/refusal.rs`), `ferridriver-test/src/browser_host/browser.rs`:57 (`Description.shared_by`),
`resources.rs`:104 (`PagesAnswerLate`), `context_config.rs`:296 (features of a persistent context).

## Hosts

| Host | Where it is today | Becomes |
|---|---|---|
| A process here | `ConnectMode::Launch`; `backend/cdp/pipe.rs`, `ws.rs`, `bidi/session.rs`:545, `webdriver/launcher.rs` | `Host::Here` |
| A container | nothing: a program that starts one | `Host::Here`, with another command in front |
| An attached endpoint | `ConnectMode::ConnectUrl`, `ConnectUrlWith`; `AutoConnect` reads `DevToolsActivePort`; `discover` commands in the config | `Host::At`, whose address is given, read from a file, or printed by a command |
| A grid | `ConnectMode::WebDriver` | `Host::Grid` |
| An Android phone | `ConnectMode::Device`, `android.rs`:642; `android/api/device.rs`:656 and `handles.rs`:105 for the device API and WebViews; `webdriver/android.rs` by Appium | `Host::Android` |
| An iOS simulator | `ConnectMode::Device`, `ios.rs`:239-442 | `Host::IosSimulator` |

`ConnectMode` or `DeviceTarget` is matched in 37 files, most of all in `state/launch.rs` (28 lines) and
`state/allocation.rs` (12).

## Refusals

Every place outside tests and installers that builds or reads `FerriError::Unsupported`, and the feature it is about.
A row that names a feature is deleted, wording and all, when that feature moves into the declared set.

| Becomes | Sites | Where |
|---|---|---|
| `bindings` | 3 | `backend/webdriver/capabilities.rs`:150,154,158 |
| `close.beforeUnload` | 1 | `backend/webdriver/api.rs`:394 |
| `contexts` | 6 | `backend/any_browser.rs`:281,324,380; `backend/cdp/browser/mod.rs`:741; `browser.rs`:613,678 |
| `cookies.byName`, `cookies.anyDomain` | 2 | `backend/webdriver/api.rs`:348,380 |
| `coverage` | 2 | `coverage.rs`:276,427 |
| `cpuProfile` | 4 | `backend/any_page.rs`:1393,1409; `backend/cdp/page_emulation.rs`:878,882 |
| deleted: the helpers that build these errors | 3 | `backend/any_page.rs`:100,101; `backend/webdriver/capabilities.rs`:104 |
| `dialogs` | 1 | `backend/webdriver/evaluation.rs`:111 |
| `downloads` | 1 | `backend/any_page.rs`:202 |
| `downloads.cancel` | 1 | `backend/bidi/page/listeners/mod.rs`:492 |
| `fileChooser` | 1 | `backend/any_page.rs`:181 |
| `gc` | 3 | `backend/bidi/page/navigation.rs`:236; `backend/cdp/page_navigation.rs`:91; `backend/webdriver/capabilities.rs`:110 |
| `geolocation` | 1 | `backend/webdriver/capabilities.rs`:123 |
| `headers` | 2 | `backend/webdriver/api.rs`:195; `backend/webdriver/capabilities.rs`:115 |
| `heapSnapshot` | 2 | `backend/any_page.rs`:1376; `backend/cdp/page_emulation.rs`:842 |
| `httpCredentials` | 1 | `backend/webdriver/capabilities.rs`:119 |
| `initScripts` | 2 | `backend/webdriver/capabilities.rs`:162,166 |
| `input.hold` | 1 | `backend/hold.rs`:91 |
| `input.touch`, `input.wheel`, `input.secondaryButton` | 3 | `backend/bidi/page/actions.rs`:76; `backend/webdriver/page.rs`:437,448 |
| `javaScriptEnabled` | 1 | `backend/cdp/page_emulation.rs`:278 |
| `launch.args`, `launch.profile`, `launch.proxy` | 3 | `backend/webdriver/launcher.rs`:36; `state/webdriver.rs`:42,58 |
| `launch.caCerts` | 2 | `pool.rs`:137; `state/launch.rs`:1091 |
| `launch.clientCertificates` | 1 | `browser_type.rs`:468 |
| `launch.headless`, `launch.headed` | 4 | `state/launch.rs`:44,1301,1593; `state/webdriver.rs`:37 |
| `launch.ignoreDefaultArgs` | 1 | `state/launch.rs`:1117 |
| `launch.server` | 1 | `browser_server.rs`:196 |
| `media.*` | 4 | `backend/any_page.rs`:1290; `backend/bidi/page/listeners/route_actions.rs`:272; `backend/cdp/page_emulation.rs`:34; `backend/webdriver/capabilities.rs`:111 |
| `metrics` | 4 | `backend/any_page.rs`:1473; `backend/bidi/page/emulation.rs`:735; `backend/webdriver/capabilities.rs`:133; `backend/webkit/page/capture.rs`:273 |
| `navigation.referer` | 1 | `frame/navigation.rs`:115 |
| `network.bodies` | 1 | `network/response.rs`:270 |
| no route: the product has none over that protocol, or negotiation gave none | 13 | `backend/bidi/browser.rs`:329; `backend/bidi/session.rs`:128,450,656; `backend/webdriver/negotiation.rs`:84; `browser_type.rs`:270,367; `state/connect.rs`:58; `state/launch.rs`:51,75,1475,1698; `state/webdriver.rs`:167 |
| `pdf` | 2 | `backend/any_page.rs`:1512; `backend/webkit/page/capture.rs`:303 |
| `permissions` | 1 | `backend/webdriver/capabilities.rs`:127 |
| `proxy.context` | 1 | `backend/any_page.rs`:1342 |
| `route` | 3 | `backend/webdriver/capabilities.rs`:134,138,146 |
| `screencast` | 4 | `backend/any_page.rs`:1537,1582; `backend/cdp/page_capture.rs`:171; `backend/webdriver/capabilities.rs`:170 |
| screenshot (annotating needs it), upload stays | 3 | `ferridriver-annotate/src/flow.rs`:1020; `ferridriver-annotate/src/lib.rs`:933; `ferridriver-annotate/src/resolver/mod.rs`:138 |
| `screenshot.fullPage` | 1 | `backend/webdriver/capture.rs`:95 |
| `screenshot.omitBackground` | 3 | `backend/bidi/page/capture.rs`:26; `backend/juggler/capture.rs`:81; `backend/webdriver/capture.rs`:51 |
| `session.cdp` | 2 | `backend/any_browser.rs`:143; `backend/any_page.rs`:1684 |
| `session.webkit` | 1 | `backend/any_page.rs`:1701 |
| `throttle.cpu`, `throttle.network` | 4 | `backend/any_page.rs`:1207; `backend/cdp/page_emulation.rs`:391,405,428 |
| `timezone` | 1 | `backend/cdp/page_emulation.rs`:263 |
| `tracing` | 14 | `backend/any_page.rs`:1423,1444,1456; `backend/bidi/page/emulation.rs`:725,730; `backend/cdp/browser/mod.rs`:1139; `backend/cdp/page_emulation.rs`:941; `backend/webdriver/capabilities.rs`:128,132; `backend/webkit/page/capture.rs`:251,262; `browser.rs`:1365,1384,1425 |
| `version.userAgent` | 1 | `browser.rs`:1292 |
| `viewport.device`, `contextOptions.live` | 5 | `backend/bidi/page/emulation.rs`:559; `backend/webdriver/context.rs`:32,40,47; `backend/webkit/page/emulation.rs`:129 |
| `viewport.hold` | 1 | `backend/hold.rs`:50 |
| `webMcp` | 2 | `web_mcp.rs`:206,462 |
| `window` | 4 | `backend/bidi/session.rs`:381; `backend/webdriver/context.rs`:82,87; `page/capture.rs`:382 |
| `workers.evaluate` | 1 | `backend/bidi/worker.rs`:50 |
| stays: a protocol that this build leaves out | 5 | `backend/any_browser.rs`:262; `backend/types.rs`:602; `state/launch.rs`:1479,1677,1685 |
| stays: a setup, a build or a misuse, no property of the browser | 23 | `accessibility.rs`:680,754; `android/adb.rs`:21; `android/api/mod.rs`:141,150; `backend/firefox_profile.rs`:222; `ffmpeg.rs`:151,157; `imaging.rs`:123,129; `options/tls.rs`:221,239; `page/inspector.rs`:220; `page/routing.rs`:163; `route.rs`:782; `state/discover.rs`:117,146; `tracing/mod.rs`:76; `ferridriver-annotate/src/flow.rs`:677; `ferridriver-annotate/src/verify/judge.rs`:23; `ferridriver-bdd/src/feature.rs`:290; `ferridriver-cli/src/commands/fetch/visit.rs`:163; `ferridriver-script/src/bindings/page/profiler.rs`:42 |
| stays: an XCUITest or driver limit met during a call; keeps its place, gets the typed variant with the nearest feature | 5 | `backend/webdriver/page.rs`:212,224; `backend/webdriver/session/native_input.rs`:271; `backend/webdriver/session.rs`:453,454 |
| stays: reads or passes on a refusal; matches the typed variant | 14 | `backend/bidi/page/emulation.rs`:424; `backend/bidi/page/mod.rs`:82,94; `backend/cdp/mod.rs`:396,407; `backend/webdriver/android.rs`:86; `backend/webdriver/session.rs`:592; `browser.rs`:891; `locator/content.rs`:807; `page/capture.rs`:932; `web_mcp.rs`:195; `ferridriver-audits/src/audit.rs`:753; `ferridriver-session/src/emulation.rs`:260; `ferridriver-transport/src/bidi.rs`:49 |
