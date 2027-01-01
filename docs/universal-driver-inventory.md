# What knows a browser by name today

The list behind [`universal-driver.md`](./universal-driver.md): every place that names or matches a product, branches on
one inside a protocol, refuses a feature, or treats a kind of host apart. Paths are below `crates/`; a path without a
crate is below `crates/ferridriver/src/`. Line numbers are those of the commit that added this file, and the migration deletes
the file with its last step.

## Products

Names, aliases, channels, finding and installing are in `crates/ferridriver-product/src/products`, one file for each
browser. What is below still tells browsers apart where one is started; the full list, name by name, is `LAUNCHERS` in
`crates/ferridriver-product/tests/names.rs`. `BackendKind` is in 56 files.

| Where | What it does with the product | Becomes |
|---|---|---|
| `options/launch.rs`:135-215 | `BrowserSelection` and `DRIVEN_BY`: which backends fit which browser | `Product::route(protocol, link)`; `Channel.route` |
| `options/launch.rs`:518 | `LaunchPlan::from_public`: extensions for Chromium alone, Safari is headed | `launch.extensions`, `launch.headless` as features |
| `browser_type.rs`:403,414 | contexts on a phone are Chromium's | `Host::Android` names its product |
| `state/launch.rs`:43-75 | which pairs start | a missing route, with the reason of the lack |
| `state/launch.rs`:782 | which live browser takes an extension | `launch.extensions` |
| `state/launch.rs`:1090 | who takes `caCerts` | `launch.caCerts` |
| `state/launch.rs`:1134 | attaching always means Chromium | the product named by the caller, or recognised |
| `state/launch.rs`:1206,1241,1298,1328-1335 | headless and window size, by product | `Mode`, and `{width}`, `{height}` in `headed_args` |
| `state/launch.rs`:1467-1593 | one launcher for each product | one launcher over `Launch`, with hooks |
| `state/webdriver.rs`:37-70 | starting Safari, Ladybird, stock Firefox | routes; hooks `SafariDriver`, `LadybirdDriver`, `FirefoxProfile` |
| `state/webdriver.rs`:114-167 | default names for a grid | `Grid.browser_name` is asked for by the caller, or the product's first alias |
| `state/discover.rs`:183-290 | Chromium's switches | the `ChromiumSwitches` hook, moved as it is |
| `device.rs`:14,15,22,23 | the product and backend of a phone | `Host::Android`, `Host::IosSimulator` |
| `browser_server.rs`:189-197 | who can be served | `launch.server` |
| `pool.rs`:84,136,153 | the default; Chromium's SPKI switch | the default product; `Launch.ca_certs` |
| `browser.rs`:543,1363,1423,1528; `context/popups.rs`:211 | Chromium only calls | features |
| `ferridriver-config/src/browser/mod.rs`:235 | Safari is headed | `launch.headless` |
| `ferridriver-mcp/src/tools/annotate.rs`:275,346,383 | Lightpanda draws only text; a headless only browser is replaced | `annotate`, `launch.headed` |
| `ferridriver-cli/src/commands/annotate.rs`:214-446 | Chromium as the fallback | the same two features |
| `ferridriver-cli/src/commands/session.rs`:116-124; `commands/fetch/mod.rs`:301; `commands/worker/wire.rs`:313-331 | defaults and pairs | `Product::route` |
| `ferridriver-test/src/browser_host/mod.rs`:332 | Safari runs one at a time | `parallelSessions` |
| `tests/e2e`, 199 lines | which assertions hold where | `needs` |

## Protocols that branch on a product

| Where | Today | Becomes |
|---|---|---|
| `backend/cdp/browser/mod.rs`:356-378 | `Server::of`: headed when not `HeadlessChrome`, `"Android"` in the user agent means one context | done by `Product::recognise`; left: the host knows a phone; the headed mode comes from the launch, and from the user agent when attached |
| `backend/cdp/browser/mod.rs`:413,990 | no touch emulation | nothing: it accepts the command and has no touch points either way |
| `backend/cdp/browser/mod.rs`:495-512 | which domains are enabled | features of those domains; `CrashesUnasked` |
| `backend/cdp/browser/launch.rs`:154-171 | Lightpanda: no flush at the end, a connection for each context | `Ends::Kill`, `ContextPerConnection` |
| `backend/cdp/browser/popups.rs`:16,292 | the placeholder target id | `TargetsNotPaused`, without the constant |
| `backend/cdp/page_capture.rs`:89 | PNG, converted by us | `JpegByUs`, `WebpByUs` |
| `backend/cdp/page_emulation.rs`:22-40,652 | the media Lightpanda is stuck at | lacks with `always` |
| `backend/cdp/page_emulation.rs`:262,388 | time zone, network conditions | lacks |
| `backend/cdp/page_emulation.rs`:472,488 | no window | `window` lacking |
| `backend/cdp/page_eval.rs`:587; `page/navigation.rs`:160-172 | frame names never arrive | `FrameNamesMissing` |
| `backend/cdp/page_interception.rs`:389 | patterns see the fragment | `FragmentsInPatterns` |
| `backend/cdp/settings.rs`:84-119 | an empty value clears | deleted: leaving a feature out clears it in blood-browser too |
| `backend/any_page.rs`:425,1681 | `is_lightpanda`; events of a raw session come on the page's | deleted, both: Lightpanda sends the events of a session on it |
| `coverage.rs`:275,426; `ferridriver-annotate/src/resolver/mod.rs`:137, `bridge.rs`:41 | Lightpanda refused | `coverage`, `session.cdp`, `screenshot` |
| `backend/cdp/lightpanda.rs` | a launcher of its own | a description: its conditions are `When::ProfileHas` and `When::Unless` |
| `backend/webdriver/capabilities.rs`:42-88 | Safari on a desktop, Chrome by Appium, XCUITest | host, and `NativeInput`, which brings the tab of the page to the front by itself |
| `backend/webdriver/negotiation.rs`:41,52 | names while a session is made | `aliases` |
| `backend/webdriver/launcher.rs`:26-135 | safaridriver, Ladybird's service | routes with a `Ready::Http`, two hooks |
| `backend/webdriver/page.rs`:102 | an address typed into Safari's bar | `DataUrlsByHand`, set by `Host::IosSimulator` |
| `backend/webdriver/browser.rs`:51,68,426; `webdriver/android.rs`:26 | Safari's windows; Chrome on a phone | `TabsWithoutDocument`, `FirstEntryLost`, `VersionUntold`; the host |
| `backend/bidi/session.rs`:241 | Safari gets a list of events of its own | `EventsByName`: subscribed one by one |
| `backend/bidi/session.rs`:381-392; `bidi/browser.rs`:213 | Firefox's own window, through its privileged scripts | `PrivilegedScripts` |
| `backend/webkit/page/mod.rs`:107 | `"Android"` in an emulated user agent | stays: it is about what is emulated, not about who is there |

These branch on a protocol where they mean a property, and become that property: `selectors/mod.rs`:172 (the family of
the engine), `options/context.rs`:507,548 (how a proxy is spelled and whether it needs our relay: `Launch.proxy`),
`context/mod.rs`:678 and `state/sessions.rs`:905 (a window for each page, no size), `context/mod.rs`:961 (`contexts`),
`frame/eval.rs`:305 and `web_mcp.rs`:397 (`OneCommandAtATime`), `page/navigation.rs`:59 (Juggler's wording, which moves
to `backend/refusal.rs`), `ferridriver-test/src/browser_host/browser.rs`:57 (`Description.shared_by`),
`resources.rs`:104 (deleted: the backend waits for the document of a new page before it gives it out), `context_config.rs`:296 (features of a persistent context).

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

What a browser cannot do is in `crates/ferridriver-product/src/lacks.rs` and nowhere else. A call is refused by
`Session::require`, or by `Session::refused_this` where the browser has the feature and this one call asks for more than
there is of it. Code that builds such an error in another way is a second path and does not belong.

`FerriError::Unavailable` is for what is no property of a browser: a program that is not installed, a part that the build
left out, a protocol that cannot drive the browser asked for, a document that a call does not fit, the limits of an
Appium session.

These places read a refusal: `backend/session.rs` and `backend/any_page.rs` pass one on as it is,
`ferridriver-session/src/emulation.rs` lists the override as unsupported, `ferridriver-annotate/src/flow.rs` starts a
browser of its own where there is one context, and the bindings turn its fields into properties of the error.
