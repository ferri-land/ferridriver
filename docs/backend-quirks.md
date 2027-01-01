# Backend quirks

Behaviour of the browsers, protocols and bindings that the protocol docs do
not state and that each cost a debugging session to find. Read the section for
the layer you are about to change.

## All backends

- **The utility-script `JSON.stringify` wrapper keeps the wire clean.** If the
  page-side wrapper returns the raw isomorphic wire object, CDP and BiDi
  re-serialise it through their own `RemoteValue` format and corrupt its tags.
  The wrapper stringifies inside the page so the backend ships a flat string,
  and Rust parses it back into `SerializedValue`. Canonical wrapper:
  `UTILITY_EVAL_WRAPPER` in `crates/ferridriver/src/backend/cdp/mod.rs`, shared
  with BiDi and WebKit.
- **Version strings come from the protocol.** BiDi takes `browserName` and
  `browserVersion` from the `session.new` capabilities; WebKit reports
  `webkit-playwright/{revision}` from the launcher; CDP reports what the
  protocol returns, unreshaped.
- **A page may leave before it has loaded.** The document a navigation asked
  for then never fires `load`, so a wait for that document alone never ends.
  `backend/navigation.rs` waits for the load of it or of any that came after,
  and answers with the response of the one asked for, by the browser's name for
  the navigation. A failed one is remembered by name too: Chromium commits its
  error page when the next `goto` may already be under way.
- **`navigations.shown` closes the requests of a document.** The readers of
  navigations and of requests differ, so `goto` waits until the reader of the
  requests has passed the commit. A page nobody listens to has no such reader:
  `follow_requests` says there is one.

## The view of a page

`injected/pageView.ts` reads each document in one evaluate, and no browser is
asked for its own accessibility tree: each has a different one, WebKit and
BiDi have none to ask for, and none says what is a frame, what reacts to a
click or what hides text. `tests/e2e/page-view-corpus.test.ts` holds the view
of every page in `tests/assets/views` to the facts listed beside it.

- **Chromium, Firefox over Juggler and over BiDi, WebKit and blood-browser show
  every fact.** Their views of the corpus differ in the scroll height alone.
- **Lightpanda has no style for what it does not draw.** Its computed style has
  no `text-decoration-line` from its own style sheet, so a struck price reads
  like one that is valid, and no `content` of `::before` and `::after`, so text
  that a style sheet adds is missing. An `svg` without text has no size there and
  is left out. `LIMITS` in the test names these three.
- **A page cannot tell who listens.** `addEventListener` leaves no trace that a
  script can read. What reacts to a click is known by its `onclick`, a pointer
  cursor that its parent does not have, a `tabindex`, or what React, Vue, Svelte,
  Solid, Angular and jQuery keep on the element. A plain listener on an element
  with none of these is not listed as `clickable`; its text is there.
- **A closed shadow root is closed to the view too**, in every browser. Its host
  says nothing about having one, so the view cannot point it out.
- **The main frame has no number in its refs, a child frame has.** Every document
  of the main frame counts on from the last ref of the one before, so a ref
  that is out of date never finds another element.

## CDP

- **An element function gets the element as `this` only.**
  `call_js_fn_value("el => ...")` sees `undefined` here, though the BiDi and
  WebDriver backends pass it as an argument too.
- **`Input.dispatchTouchEvent` needs `Emulation.setTouchEmulationEnabled`
  first**, or DOM touch listeners never fire. It surfaced only as a failure in
  the full suite that passed in isolation.
- **`Runtime.bindingCalled` is consumed on the same task as
  `executionContextCreated` and `executionContextDestroyed`.** A separate
  broadcast subscription races the frame-context tracker: a binding call from
  a fresh iframe document resolves against a map that has not caught up,
  misroutes to the main frame, and strands the caller's promise. Resolution
  happens inline in the tracker loop; the user callback is spawned.
- **A frame of another site and a worker speak through sessions of their own.**
  The request for such a frame's document starts in the session of its parent
  and ends in its own, so one consumer reads them all in wire order
  (`tap_requests`). A worker attaches through the browser and through its page;
  only the second counts. Chromium keeps two loopback sites in one process
  unless it is launched with `--site-per-process`.
- **`Fetch.requestPaused` calls a `fetch()` "XHR".** Only
  `Network.requestWillBeSent` tells the two apart, and it comes from another
  process, before or after.
- **WebKit kills its network process over a download cancelled too early.**
  `Playwright.downloadFilenameSuggested` comes before the file is created. A
  cancel in between makes the UI process treat `DidCreateDestination` as an
  invalid message, and every request of every context in that browser fails
  with "WebKit encountered an internal error". Look for "Received an invalid
  message" in `log show`.
- **Safari's BiDi is a stub (27.2).** Its `session.subscribe` succeeds and no
  event ever comes. Navigations are called `placeholder_navigation`,
  `browser.createUserContext` answers without an id, every `storage` command
  fails with `InternalError`, and there is no `input` or `network`. A launched
  Safari is driven over Classic alone.
- **Headless Firefox opens the file picker of macOS.** A click on a file input
  that nobody listens to puts the system's panel in front of the user's
  windows. Juggler intercepts choosers on every page of a headless browser, and
  BiDi dismisses them with `unhandledPromptBehavior.file`.
- **blood-browser answers as Chrome.** `Browser.getVersion` gives `Chrome/151` as the
  product and `blood-browser 0.1.3` as the `revision`, which is what it is told by,
  over `connectOverCDP` too.
- **Lightpanda accepts what it does not do.** It reports `Chrome/<v>`, without
  `Headless`. It answers `Emulation.setEmulatedMedia`, `setTouchEmulationEnabled`,
  `setTimezoneOverride` and `Browser.getWindowForTarget` with success, and nothing
  changes. What it lacks is listed in `ferridriver-product`, not found by asking.
- **Lightpanda cuts the last byte off the `Cookie` header of a paused request.**
  `InterceptedRequest::fetch` leaves an inherited `cookie` out for every browser, and
  `HttpClient` adds those of the context.
- **Lightpanda refuses `undefined` as the key of `IDBObjectStore.add`** where the
  store has a `keyPath`, so `storageScript.ts` passes a key only when there is one.

## WebKit

- **Per-target state is dropped on every cross-document navigation.** The
  backend swaps the target session, so anything applied through target-session
  commands (`Network.setExtraHTTPHeaders`, `Page.setEmulatedMedia`,
  `Page.overrideUserPreference`, `Page.setForcedColors`) is stashed on
  `WebKitPage` and replayed in `handle_provisional_target_created`, mirroring
  Playwright's `_updateState`.
- **`Page.overrideUserPreference` rejects `value: null`, and a name-only call
  does not clear a live override.** Removal is Playwright's full replay: always
  send all five emulation commands, `setEmulatedMedia` first, and remove a
  preference by not re-asserting it.
- **Print media suppresses `prefers-color-scheme` overrides.** While
  `Page.setEmulatedMedia` is `print` the colour-scheme preference stops
  matching, and returns when media is cleared. Engine semantics: Playwright's
  own `page-emulate-media` spec never asserts the print and dark combination.
- **Colour-scheme tests are baseline-aware.** The Playwright WebKit build reads
  the real macOS appearance, so a dark system starts with
  `prefers-color-scheme: dark` true, while headless Chromium starts light.
  Capture the baseline before overriding and assert it returns.
- **Wheel events need a painted frame first.** `Input.dispatchWheelEvent` is
  dropped silently unless preceded by `Page.updateScrollingState` and a
  double `requestAnimationFrame` round trip (`WebKitPage::wait_for_compositor_frame`);
  one frame is not enough right after `setContent`.
- **`Page.snapshotRect` produces PNG only.** `screenshot({ type: 'jpeg' })`
  transcodes in Rust through the `image` crate (default quality 80, like
  Playwright's jpeg-js path); webp is `Unsupported`, Chromium-only in
  Playwright too.
- **The utility world is announced right after the normal world for the same
  frameId.** `Runtime.executionContextCreated` fires twice per document,
  `type: "normal"` then `type: "user"` named `__playwright_utility_world__`. A
  frame-to-context map that keeps the last write anchors frame-scoped
  evaluates in the utility world, where page globals such as the WebSocket
  mock's `__pwWebSocketDispatch` do not exist. Track `type == "normal"` only,
  mirroring the CDP tracker's `isDefault` filter.
- **A page the browser closes is reported only by
  `Playwright.pageProxyDestroyed`**, on the browser session. `window.close()`
  sends nothing on the page's own sessions that says the page is gone, so
  without that event the page stays open to ferridriver, never emits
  `close`, and stays in `context.pages()`. Mirrors
  `wkBrowser._onPageProxyDestroyed`.
- **User worlds have no start script and no binding.** `Page.createUserWorld`
  gives every frame a context of that name, but `Page.setBootstrapScript` and
  `Runtime.addBinding` reach the page's own world only. `PrivateWorld` starts
  its scripts from `Runtime.executionContextCreated` and hears from them
  through a call left waiting on a promise. A call into a document that went
  away gets no answer, so whoever waits checks that the context is still the
  frame's.
- **`callFunctionOn` is synthesised through an inline `evaluate`.** Every handle
  is reachable from page-side JS through the page-side handle registry, so no
  extra protocol method is needed.

- **A document keeps the user agent a script has read.** `Page.overrideUserAgent`
  changes requests at once, but `navigator.userAgent` is cached by the document
  on its first read, so after `context.setUserAgent` such a page shows the old
  value until it navigates.

- **A cleared position is still handed to the next page that asks.**
  `Playwright.setGeolocationOverride` without a `geolocation` tells the open
  watches that the position is unavailable, but WebKit keeps the last one and
  gives it to whoever starts asking later, in Playwright too. Firefox is the
  other way round: a later request fails and an open watch hears nothing.

- **Another process numbers its frames and contexts afresh.** What was kept by
  frame or context id must go when a provisional target commits, or a frame of
  the new page runs its scripts in a context of the old one and never answers.
  It must not go before: until the commit the old page is alive, its workers
  with it.
- **`Network.requestIntercepted` does not say what the request is for.** The
  `Network.requestWillBeSent` just ahead of it does. `Page.loadEventFired`
  comes for child frames as well, and names the frame.
- **On Linux and Windows `devicePixelRatio` has the zoom of the page in it.** A
  mobile page without a viewport tag is laid out 980 px wide and shown smaller,
  and a scale factor of 2 then reads 0.8 there. The scale is applied all the
  same: ask `matchMedia('(resolution: 2dppx)')`, which every engine answers
  alike.

## BiDi

- **The `wait` of `browsingContext.navigate` is for that one document.** A
  navigation is sent with `none` and waited for by its events.
- **Firefox renames a navigation that leaves a page while it loads.** The
  answer to `browsingContext.navigate` and the `load` of the page that was left
  carry one id, sometimes with a `navigationStarted` of its own, and what
  commits is another one that started for the same address. About one such goto
  in forty did so on a loaded machine, and the request keeps the first name.
  `Navigations` takes the latest to start for the address.
- **Firefox leaves out an unfinished UTF-8 character at the end of a body.**
  `network.getData` calls such a body a string and gives it without those
  bytes; anywhere else they make it base64.
- **Firefox goes through every body it has kept on each response.**
  `network.addDataCollector` keeps them until the collector is removed, closing
  the context does not, so one collector for the session makes every page slower
  than the one before. Each user context has its own, removed with it.
- **Half the time of a stock Firefox on a page with 200 modules is its network
  events.** It builds them for whoever subscribes, and the mere observer costs as
  much as their content. No preference changes that, and `page.requests()` tells
  of requests that nobody asked for beforehand, so the subscription stays.
- **Firefox tells the page nothing of a mouse move to where the mouse is.**
- **BiDi marks referenced elements with `data-fdref="<id>"`.** `innerHTML`
  serialises as `<b data-fdref="4">world</b>` where CDP and WebKit return
  `<b>world</b>`. Assert on substrings.
- **Playwright's own BiDi backend is the reference** for what BiDi can and
  cannot do (`packages/playwright-core/src/server/bidi/`). It drops some
  features (`referer` on `goto`) and works around others with
  `network.setExtraHeaders`; matching or beating it is the bar.
- **The default user context goes by the session's `acceptInsecureCerts` for
  good.** No command changes it later, so a launch asks for what
  `ignoreHTTPSErrors` says and nothing else. A user context can be stricter or
  laxer than its session, except in Chromium.

## Deviations

What a browser offers like the others and answers otherwise on the wire. Each has a
name in `ferridriver-product`, which says who has it, and the code asks a session for
the name and never for the browser. The tests named here fail when the workaround is
taken out.

- **`targetsNotPaused`** (Lightpanda). `Target.setAutoAttach` asks for new targets to
  wait for the debugger, and there they run at once. Elsewhere "does not wait" means
  "was there before us". Here a target is new when it has an opener, which a
  `noopener` popup has too, or when this connection made its context. The one that
  Lightpanda announces on attaching has neither. `tests/e2e/page-popup.test.ts`.
- **`contextPerConnection`** (Lightpanda). A connection holds one browser context, so
  `backend/cdp/connections.rs` opens one for each. Targets are numbered by connection,
  and two contexts both hold an `FID-0000000001`: look a target up in its context.
  `tests/e2e/deviations.test.ts`.
- **`endsBySignal`** (Lightpanda). `lightpanda serve` serves on after its last connection
  closed, so one with a profile gets a `SIGTERM` and is waited for: the cookies are
  written by then. One without a profile is killed. `tests/e2e/persistent-profile.test.ts`.
- **`fragmentsInPatterns`** (Lightpanda, blood-browser). A `urlPattern` of `Fetch.enable`
  is held against the address with its `#fragment`, so one that does not end in `*`
  misses it and gets a `*`. `tests/e2e/deviations.test.ts`.
- **`crashesUnasked`** (blood-browser). `Inspector.enable` is answered once the script of
  the page is done, which is never in a popup that opens a dialog at once, and a crash
  is told of without it. `tests/e2e/context-dialog.test.ts`,
  `crashes_are_asked_for_where_they_do_not_come_unasked`.
- **`frameNamesMissing`** (Lightpanda). `Page.frameNavigated` and `Page.getFrameTree` have
  no name, though the `window` of the frame has it. So the frames are asked for theirs
  before a navigation is given back. `tests/e2e/deviations.test.ts`.
- **`jpegByUs`**, **`webpByUs`** (Lightpanda). `Page.captureScreenshot` gives a PNG whatever
  it is asked for, which ferridriver encodes again. `tests/e2e/element-screenshot.test.ts`.
- **`realmsMadeLate`** (Lightpanda, blood-browser). A frame without scripts has no
  JavaScript realm until somebody needs one, and a script for every document makes
  one: 1.4ms on blood-browser, where the frame takes 0.1ms. So the copy of the natives
  is installed by the first call that needs it. `a_new_page_is_given_no_script_where_one_would_make_a_realm`
  counts the commands.
- **`eventsByName`** (Safari over BiDi). `session.subscribe` takes `browsingContext` and
  sends nothing for it (WebKit bug 291371), so each event is named.
  `events_are_named_where_a_module_brings_none`.
- **`privilegedScripts`** (a Firefox that ferridriver launched). It lets scripts into its
  own window, where they can do what BiDi has no command for. `tests/e2e/emulate-media-features.test.ts`.
- **`oneCommandAtATime`** (classic WebDriver). A script that waits in the page holds back
  the command it waits for, so the wait is asked for again and again.
  `tests/integration/webdriver-page-content.test.mjs`.
- **`nativeInput`** (Safari on a device). Appium makes input in the app, where the tab in
  front gets it, so the tab of the page is brought there first.
  `input_is_made_in_the_app_only_on_a_device`.
- **`dataUrlsByHand`** (Safari on a device). Safari refuses to be sent to a `data:`
  address, so it is typed into the address field.
  `a_data_address_is_sent_only_to_a_browser_that_takes_it`.
- **`tabsWithoutDocument`** (Safari on a Mac). A new tab answers `no such window` to cookie
  commands until it is sent somewhere, so it goes to `about:blank` first.
  `a_new_tab_is_sent_somewhere_only_where_it_has_no_document`.
- **`firstEntryLost`** (Safari on a device). The first navigation of a tab that
  `window.open('about:blank')` made replaces its history entry. When it swaps processes
  too, the entry still says `about:blank`, and going back shows a blank page. With an
  entry below, the first navigation is an ordinary one.
  `a_tab_gets_an_entry_to_go_back_to_where_its_first_one_is_lost`.
- **`versionUntold`** (Safari on a device). The session has no `browserVersion`; the user
  agent of the page has it. `xcuitest_discovers_version_and_preserves_async_results_and_errors`.

## Classic WebDriver

- **There is no private world.** Scripts run in the page's own, nothing runs
  before a document's scripts, and nothing calls back. `PrivateWorld` asks the
  page every 120ms, and only while a script is installed.

## QuickJS bindings

- **The VM is single-threaded and is entered only from its own thread.**
  `tokio::spawn` plus `async_with!` from an event callback drives the
  interpreter concurrently with the script's own execution and dies with a
  silent SIGSEGV (the MCP child exits; tests see a broken pipe). Send events
  through a channel to a `ctx.spawn` pump on the interpreter thread. JS
  listeners have one, in `bindings/listeners.rs`: add an emitter there rather
  than a pump. `bindings/sidecars.rs` has its own.
- **A pump never waits for a listener.** One that awaits the next event would
  keep that event from coming.

## Event plumbing

- **State-mutating protocol consumers use the lossless taps.** Tolerating
  `Lagged` on a tokio broadcast still loses the dropped events, and a lost
  `Fetch.requestPaused`, `executionContextCreated` or `downloadWillBegin`
  corrupts tracker state or hangs the page. Use the wire-ordered unbounded
  taps: CDP `tap_event_methods` and `tap_event_domains`,
  `BidiTransport::tap_events`, WebKit route subscriptions. Broadcast is for
  best-effort fan-out only: screencast frames, transient waits.
- **Broadcast loops use `crate::events::recv_tolerant`.** A bare
  `while let Ok(e) = rx.recv().await` exits on the first `Lagged` during an
  event storm and silently disables the listener for the rest of the page's
  life; `recv_tolerant` skips `Lagged` and exits only on `Closed`.
- **Page-event teardown listeners stay synchronous.** A `PageEvent` consumer
  that awaits slow work (an evaluate into a dead frame waiting on frame-context
  resolution) processes navigation events late and tears down state the new
  document just created. Do the bookkeeping inline; spawn anything slow.

## Processes and test servers

- **A browser child's piped stderr is drained for its whole life**
  (`backend/process.rs::drain_child_stderr`). Chrome logs every renderer
  console message to stderr; at 64KB unread, about 1000 `console.log` calls,
  it blocks in `write(2)` on the thread routing DevTools traffic and every CDP
  command and event freezes, observed as 30s `Runtime.evaluate` timeouts.
  Playwright drains unconditionally (`processLauncher.ts`). Regression test: the console storm case in
  `tests/integration/core-page-contracts.test.mjs`.
- **Test HTTP servers spawn a thread per connection and reply
  `Connection: close`.** WebKit opens a speculative preconnection that carries
  no request and holds it idle for about 60s; a one-connection-at-a-time
  accept loop blocks reading it while the real request starves, observed as
  30s `goto` timeouts.
- **A page can reach every listener on loopback.** It can open a WebSocket
  (only `Origin` tells), post a body to a protocol that is not HTTP (the head
  arrives as garbage in front of it), and be the same origin once its name
  resolves to 127.0.0.1 (only `Host` tells). A new listener goes through
  `ferridriver_types::callers`, hangs up at the first thing it cannot read, or
  asks for a secret. `tests/integration/hostile-page.test.mjs` tries all three.
