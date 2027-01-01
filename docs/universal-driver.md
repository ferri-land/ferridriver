# A driver for any browser

The design being built. Capabilities exist: `Feature`, `Features`, `Lack`, `Support` and `Refused` in `ferridriver-product`,
and a `Session` that answers for a browser. So do products as data: `Product`, `Description`, `Channel`, `Find`, `Release`,
`VersionFrom` and `Tell`, with one installer and one finder over them. Tests say what they need of a browser. The
measuring tools are in `scripts/universal/`. The rest is ahead.

ferridriver drives seven browsers over five protocols. Which browser is on the other side is a closed enum that the
launcher, the pool, the configuration, the bindings, the CLI and the tests each match on, and what a browser cannot do
is found out when a call fails. This says how a browser becomes a description, so that the next one needs no code, and
one that nobody compiled in works from configuration.

The full list of what knows a browser by name today, with the place and what each becomes, is in
[`universal-driver-inventory.md`](./universal-driver-inventory.md).

## What is there

- `BackendKind` (six pairs of protocol and transport) is in 56 Rust files, `ConnectMode` or `DeviceTarget` in 37.
- Where a launcher still tells one browser from another is listed, name by name, in
  `crates/ferridriver-product/tests/names.rs`. A name in any other place fails that test.
- `Unsupported` is built or read in 177 places outside tests and installers. The answer is free text, and comes at one
  of four times: before the start, when a page is opened (and then the page is gone), at the call, or never. In the light browsers
  "never" is the common one: a wrong answer or a timeout.
- 28 of the 177 are about the machine, the build or a misuse (`ffmpeg` is not installed), and share the error with the rest.
- Hosts come in by side doors. `DeviceTarget` answers a product and a backend of its own, a grid is a string,
  and a phone is recognised in the CDP backend by `"Android"` in the user agent.

The end-to-end suite on Linux, 1,637 tests, four workers:

| | pass | skipped | fail | of those that fail, refused |
|---|---|---|---|---|
| Chromium over a pipe | 1,623 | 12 | 2 | |
| Chromium over a WebSocket | 1,544 | 91 | 2 | |
| Firefox (Juggler) | 1,485 | 150 | 2 | |
| Firefox (BiDi) | 1,491 | 145 | 1 | |
| WebKit | 1,488 | 148 | 1 | |
| blood-browser 0.1.14 | 1,528 | 90 | 19 | 0 |
| Lightpanda 1.0.11 | 1,337 | 153 | 147 | 24 |
| Ladybird 2026.53.1 | 1,158 | 145 | 334 | 192 |

Up to two failures in each row are the same: tests of a certificate that expect it to be signed by itself, where the
fixture server now signs it with an authority. In the two light CDP browsers 142 of 166 failures were a wrong
answer, a timeout or some other error, and not "this browser cannot". That is what the design has to end.

## The design in one table

Four things that are mixed today, each with one owner:

| | Is | Lives in |
|---|---|---|
| Product | which browser: data | `ferridriver-product`, a new crate that depends on serde alone |
| Protocol | how it is spoken to: code | `backend/*`, as today |
| Host | where it runs: code | `host/*` in core |
| Session | what this one connection can do | core, made once at the start from the other three |

A protocol asks the session what holds, and never which product it is.

## Types

### Product

```rust partial
/// A browser. `Copy`, compared by address: one description, one handle.
#[derive(Clone, Copy)]
pub struct Product(&'static Description);

type Text = Cow<'static, str>;
type List<T> = Cow<'static, [T]>;

pub struct Description {
  pub name: Text,                    // "blood-browser": what a user writes
  pub title: Text,                   // "Firefox": what a sentence says
  pub aliases: List<Text>,           // what else it calls itself: "chrome", "MicrosoftEdge"
  pub session_name: Option<Text>,    // what a W3C session is asked for by, where that is not its name
  pub family: Family,                // Chromium | Gecko | WebKit | Own
  pub routes: List<Route>,           // the ways to drive it, best first
  pub channels: List<Channel>,       // msedge, moz-firefox, chromium-headless-shell
  pub headless_channel: Option<Text>, // the one that is meant without a window
  pub find: Find,                    // variables, then our cache and Playwright's, then places
  pub release: Option<Release>,      // source, assets, builds; what `install` reads
  pub version: VersionFrom,          // Command(args) | Driver(args) | Directory | Wire(field)
  pub oldest_safe: Option<Text>,
  pub told_by: List<Tell>,           // how a running one is recognised where it goes by another's name
  pub lacks: List<Lack>,
  pub lacks_over: List<(Protocol, List<Lack>)>,
  pub measured: List<Protocol>,      // where the end-to-end suite has run against it
  pub deviations: Deviations,
  pub deviations_over: List<(Protocol, Deviations)>,
  pub shared_by: u8,            // test workers that may share one process
}

/// One way to drive it: a protocol over a link, and how it is started for that.
pub struct Route { pub protocol: Protocol, pub link: Link, pub guard: Guard, pub launch: Launch }

pub enum Link {
  Pipe,                                      // descriptors 3 and 4, NUL between messages
  Socket { ready: Ready, path: Text },       // a WebSocket
  Http { ready: Ready },                     // a W3C service
}

/// How the address is learnt.
pub enum Ready {
  Line { pattern: Text },                    // printed; the first group is the address
  PortFile { name: Text },                   // DevToolsActivePort in the profile
  JsonFile { arg: Text, port: Text, path: Text },
  Http { path: Text },                       // on a port that we chose: {port}
}

/// What keeps others out of the link.
pub enum Guard {
  Pipe,                                      // nobody else can reach it
  Token { env: Text },                       // a secret for each launch, sent as a bearer token
  Pages,                                     // the browser checks Origin and Host itself
  None,                                      // refused
}

pub struct Launch {
  pub args: List<Arg>,                       // in the order of the command line
  pub env: List<(Text, Text)>,
  pub headless: Mode,                        // Both | Only | Never
  pub credentials: Credentials,              // of a proxy: Challenge | InUrl | Relay
  pub ends_by: Ends,                         // Command | Kill
  pub hook: Option<Hook>,
}

pub struct Arg { pub words: List<Text>, pub when: When }

pub enum When {
  Always, Headless, Headed, Size, Profile, ProfileHas(Text), Proxy, Bypass, CaCerts,
  Unless(Text),                              // the caller gave no such switch
}
```

Placeholders in `words`: `{port}`, `{dir}` (a directory for this launch), `{profile}`, `{proxy}`, `{bypass}`,
`{width}`, `{height}`, `{ca}`. One list of conditional arguments says what `profileArgs`, `proxyArgs` and
the like would each say apart, and it keeps their order. It also expresses all that `lightpanda.rs` does in code today: pass
the cookie jar only when it exists, and raise a limit only when the caller did not set it.

`Hook` is a closed enum for what data cannot say: `ChromiumSwitches` (the default list and the merging of feature
switches), `FirefoxProfile` (preferences and locks), `WebKitBuild`, `SafariDriver` and `LadybirdDriver`. A configured
browser may name `chromium-switches` alone. Nothing else in Rust names a product.

Shipped descriptions are constants. A configured one has the same type and is leaked once for each distinct
content. `BrowserType` and `Product` stay `Copy`, and a server that lives for months holds as many as it has read
different ones.

Until a browser has routes, `lacks_over`, `deviations_over` and `measured` name the protocol themselves. They move into the `Route` then, as does
the `protocol` of a channel, and the table of backends in `options/launch.rs` goes.

`places` is one ordered list, and not a list for `PATH` and one for each system. Which comes first differs by browser, and
each place says itself which system it is of. `skips_snaps` is there because a Firefox in a snap keeps its debugging port to itself.

What the code showed about the fields:

- `session_name`: Chromium is `chromium` to us and `chrome` to its driver. Its first alias was to say that, but the order of a
  list is a poor place for a meaning.
- `VersionFrom::Driver`: Safari's version is known to safaridriver, another program.
  `VersionFrom::Directory`: Playwright's builds of WebKit answer no version, and the directory has the number of the build.
- A `Release` has a list of `Build`s, each with its machine, asset and program. Where the program is differs between
  the builds of one release, and builds of former versions in a cache have it in yet another place.
- `pinned`: Playwright's Firefox and the protocol spoken to it go together, so the newest is the wrong one.

Chrome, Edge and the headless shell stay channels of `chromium`. A `Channel` has its own `find`, may pick a route
(`moz-firefox` picks BiDi) and may add lacks (the headless shell has no window). It also has the directories of the user's
`profiles`, since attaching to a running Chrome reads `DevToolsActivePort` there and each edition has its own.

Finding asks in one order for every browser: a variable, our cache, Playwright's cache, the places. A variable that names no file is an
error and not a reason to look on, and a channel never opens another browser.

### Protocol

`Protocol` (`Cdp`, `Juggler`, `WebKit`, `Bidi`, `WebDriver`) stays, and so does enum dispatch in `AnyPage` and
`AnyBrowser`. It lives in the product crate, because a description names protocols. `BackendKind` goes: the transport is
the `Link` of the route.

### Capability

```rust partial
/// What a caller can ask of a browser. The names are public.
#[repr(u8)]
pub enum Feature { Contexts, Popups, Dialogs, Route, /* 88 in all */ }

/// A set of them: a u128, `Copy`.
pub struct Features(u128);

pub struct Lack {
  pub feature: Feature,
  pub why: Text,                 // "its pages always see the light scheme"
  pub instead: Option<Text>,     // "launch it with env OBSCURA_TIMEZONE"
  pub always: Option<Text>,      // the value it is stuck at: asking for that one is no error
}

pub enum Support { Yes, Unverified, No { why: Text, instead: Option<Text> } }
```

One table in `ferridriver-product` holds each feature with its public name, its level and one sentence:

| Level | Features |
|---|---|
| 1 Reads | `navigation`, `history`, `evaluate`, `frames`, `content`, `locators`, `accessibility` |
| 2 Interacts | `input.mouse`, `input.wheel`, `input.secondaryButton`, `input.keyboard`, `input.files`, `fileChooser`, `dialogs`, `popups`, `contexts`, `initScripts`, `bindings`, `console`, `workers`, `workers.evaluate` |
| 3 Network and state | `network.events`, `network.bodies`, `network.webSockets`, `route`, `headers`, `offline`, `httpCredentials`, `proxy.context`, `cookies`, `cookies.anyDomain`, `storage`, `downloads`, `permissions`, `geolocation`, `userAgent`, `locale`, `timezone`, `javaScriptEnabled`, `bypassCSP`, `serviceWorkers.block`, `navigation.referer`, `close.beforeUnload` |
| 4 Pictures and media | `screenshot`, `screenshot.fullPage`, `viewport`, `viewport.device`, `viewport.mobile`, `viewport.screen`, `media.colorScheme`, `media.reducedMotion`, `media.forcedColors`, `media.contrast`, `media.print`, `screencast`, `input.touch` |
| 5 Parity, by family | `screenshot.omitBackground`, `pdf`, `pdf.pages`, `tracing`, `coverage`, `session.cdp`, `launch.extensions`, `downloads.cancel` |
| Beside the levels | `cpuProfile`, `heapSnapshot`, `metrics`, `gc`, `throttle.cpu`, `throttle.network`, `serviceWorkers`, `webMcp`, `session.webkit`, `window`, `annotate`, `input.hold`, `viewport.hold`, `contextOptions.live`, `clientCertificates`, `crashes`, `version.userAgent`, `parallelSessions`, `launch.args`, `launch.ignoreDefaultArgs`, `launch.profile`, `launch.proxy`, `launch.headless`, `launch.headed`, `launch.caCerts`, `launch.server` |

The rule that keeps it short: a feature is split only when two browsers that we drive differ inside it.

What one call asks for and the feature does not cover is refused as that feature, with a reason of its own: a tap with a
held key over BiDi is `input.touch`, "a tap cannot carry modifiers". `supports` stays true.

A level is the highest one where a browser lacks nothing, there or below. Until the conformance run exists it is
worked out from the lacks alone.

### Deviation

What the caller does not see: the feature is there, and the wire differs.

```rust
pub struct Deviations(u64);      // a set, `Copy`
```

| Deviation | Who has it |
|---|---|
| `TargetsNotPaused`: a new target runs at once | Lightpanda, Obscura |
| `ContextPerConnection` | Lightpanda |
| `EndsBySignal`: serves on after its last connection closed | Lightpanda |
| `FragmentsInPatterns` | Lightpanda, blood-browser |
| `CrashesUnasked`: do not wait for `Inspector.enable` | blood-browser |
| `FrameNamesMissing` | Lightpanda |
| `JpegByUs`, `WebpByUs`: we convert from PNG | Lightpanda has both, Moli the second |
| `EventsByName`: subscribed one by one | Safari over BiDi |
| `PrivilegedScripts`: scripts in the browser's own window | Firefox that we launch |
| `RealmsMadeLate`: a script for every document costs each frame a realm | Lightpanda, blood-browser |
| `OneCommandAtATime` | classic WebDriver |
| `NativeInput`, `DataUrlsByHand` | Safari on iOS |
| `FirstEntryLost`: the first page of a tab replaces the blank one in its history | Safari on iOS |
| `VersionUntold`: only the user agent has it | Safari on iOS |
| `TabsWithoutDocument`: a new tab has none until it is sent somewhere | Safari on a Mac |

Each has a paragraph in `docs/backend-quirks.md` and a test that fails when the workaround is taken out. When that test passes without
it, the conformance run says that the deviation can go.

A session has those of its product and protocol, and those that its start told of: Safari on iOS and a Firefox that
we launched are known by the capabilities and by who started them. These are in `met`, and no description
has them.

`TargetsNotPaused` replaces a constant (`BID-STARTUP`) by a rule that needs no name: a target that runs already is new when it has
an opener, which a `noopener` popup has as well, or when its context was made over this connection. Chromium's rule, "it waits for us", stays for the
others.

### Host

```rust partial
pub enum Host {
  Here(Process),              // started by us; a container is a process with another command in front
  At(Endpoint),               // an address, headers, timeout; given, read from a file, or printed by a command
  Android(AndroidOptions),    // Chrome or a WebView, over adb
  IosSimulator(IosOptions),   // Safari, by Appium
  Grid(Grid),                 // a W3C endpoint with capabilities
}

impl Host {
  async fn link(&self, route: &Route) -> Result<Connected>;  // what it can be spoken to through, and what ends it
  fn lacks(&self) -> &'static [Lack];                        // a phone: contexts, window; a simulator: input.wheel
  fn deviations(&self) -> Deviations;
  fn shares_files(&self) -> bool;                            // whether a path here means the same there
}
```

It replaces `ConnectMode` and `DeviceTarget`. The user agent is no longer read to find a phone.

### Session

```rust partial
pub struct Session {
  pub product: Product,
  pub protocol: Protocol,
  pub version: Arc<str>,
  pub features: Features,
  pub deviations: Deviations,
}
```

Made once and never changed. Every page holds it behind an `Arc`, so asking for a feature is a test of one bit. It keeps
the lacks that the start told of beside the set, since a refusal has to say why.

A fact can also belong to a pair: what Firefox does not do over BiDi and does over Juggler is neither the
browser's lack nor the protocol's. Such a list goes with the route once routes exist.

## How a capability travels

**Declared.** Each protocol has a constant set of what its code does. A product states only what it lacks, so a
browser that speaks CDP well is a short description. A host takes away what a phone or a grid cannot do.

**Settled once**, when the browser has answered its first message:

```
features = protocol.does() - product.lacks - channel.lacks - host.lacks - refused by negotiation
```

Negotiation is what the start tells already: the version, the W3C capabilities, whether BiDi has user contexts.
Firefox over BiDi has to be launched by us for some media and its window, and a browser without a window lacks `window`.
No command is sent to find out. Obscura answers `{}` to every emulation command it does not know, and gives the code
for "method not found" to every kind of failure, so an answer proves nothing.

**Asked at one entry.** Each dispatched call asks first:

```rust partial
pub async fn pdf(&self, options: PdfOptions) -> Result<Vec<u8>> {
  self.require(Feature::Pdf)?;
  page_dispatch!(self, pdf(options))
}
```

Context options are features too and are asked for together before a page opens, so a refusal leaves nothing behind.
Launch options are asked of the product before a process starts. A backend that never does something has no stub: its
arm in the dispatch gives the same refusal, and a test over all pairs of protocol and feature holds the declared sets to that.

**Refused in one type:**

```rust partial
FerriError::Unsupported(Box<Refused>)
pub struct Refused { pub browser: Text, pub feature: Feature, pub why: Text, pub instead: Option<Text> }
// page.requestGC: Lightpanda has no gc: it collects no garbage on request. Instead: use Chromium
```

The 28 refusals about a machine, a build or a misuse become `FerriError::Unavailable(String)`. So do the ones about one
document (WebMCP in a page that is not a secure context) and the limits of an Appium session, such as the time it gives a script.

Waiting for an event that a browser never sends is refused like a call. Listening for it is not: a listener
that never hears anything is what `page.on('crash')` is in every browser.

**A browser that disowns a command** it was said to have gives the same error for that call. `Refusal::Unknown` reads
the wording and learns three more: `Unknown … method`, `UnknownMethod` and `Unknown domain`. It never reads the
code. The session does not change: the description is wrong, and the conformance run says so.

**Seen before the call:**

| Where | What |
|---|---|
| Rust | `product.support(Feature::Pdf)`, `browser.support(..)`, `browser.supports(..)` |
| TypeScript, Node, scripts | `chromium().supports('pdf')`, `browser.support('timezone')` answers `{ state, why, instead }`; `error.feature`, `error.browser`, `error.instead` |
| Tests | `test('prints', { needs: ['pdf'] }, …)`, the same in `test.describe` and `test.describe.configure`, `#[ferritest(needs = "pdf")]`, `@needs:pdf` in BDD |
| Doctor | version, level, lacks and link guard of each configured browser |
| CLI | `ferridriver browsers`, `ferridriver browsers check NAME` |
| MCP | `connect` and `page(action='instances')` answer with the level and the lacks |

## A browser from configuration

```toml
# ferridriver.toml
[browser.products.moli]
executable = "moli"                       # on PATH, or a path; "$MOLI_PATH" reads a variable
backend = "cdp"
transport = "pipe"
args = ["serve", "--layout", "--resource", "--remote-debugging-pipe"]
profileArgs = ["--profile-dir", "{profile}"]
proxyArgs = ["--http-proxy", "{proxy}"]
bypassArgs = ["--http-no-proxy", "{bypass}"]
caArgs = ["--ca-cert", "{ca}"]
defaultArgs = { "--log-level" = "error" } # only where the caller gives no such switch
headless = "only"                         # "both", "only", "never"
versionArgs = ["--version"]
oldestSafe = "1.1.21"
deviations = ["webpByUs"]

[browser.products.moli.lacks]
"throttle.cpu" = "Moli has no CPU throttling"
"window" = { why = "it has no window" }
"timezone" = { why = "...", instead = "...", always = "UTC" }   # the long form

[[test.projects]]
name = "moli"
[test.projects.use]
browserName = "moli"
```

For a socket: `transport = "ws"`; `ready` as `{ line = "listening on (ws://\\S+)" }`,
`{ portFile = "DevToolsActivePort" }`, `{ jsonFile = "--ready-file", port = "port", path = "websocket_path" }` or
`{ http = "/json/version" }`; and `guard` as `{ token = "OBSCURA_CDP_TOKEN" }` or `"pages"`. A socket without a guard
is an error that says how to state one.

- The keys are camelCase like the rest, and `backend` and `transport` are the names the configuration has today.
- From then on the name works wherever a browser is named: `--browser`, `browserName`, `[browser] browser`, MCP
  `connect`, `browserType('moli')`, a worker's job, `fetch`. Names are resolved after all layers are merged.
- An unknown feature, deviation, placeholder or key is an error with the nearest name. A shipped name cannot be
  redefined. `extends = "chromium"` starts from a shipped description, for a build of one's own.
- It can state where it is published, and then `ferridriver install moli` fetches it as it does any other:

  ```toml
  [browser.products.moli.release]
  github = "acme/moli"                    # the newest release, whose assets GitHub lists with their SHA-256
  # version = "1.1.21"                    # this one and no newer

  [[browser.products.moli.release.builds]]
  on = "linux-x64"
  asset = "moli-x86_64-linux.tar.gz"
  program = "moli"
  ```

  From any other address, `url` with `{version}` and `{asset}` in it, the description states `version` and for each build
  its `sha256`. It is the same `Release`, read by the same installer, cache, finder, update and removal.
  Nothing is unpacked before its digest matches, and no digest is an error. Names and directories stay inside the cache and never
  take those of a shipped browser. `executable` may be left out then. Starting a browser never fetches one: the error names
  the command. `extends` takes the description and not the release, or a build of one's own would be replaced by the shipped one.
- What its protocol does and it does not lack is `Unverified`: `supports` is true and `support` says that nobody checked.
  `ferridriver browsers check moli` runs the conformance suite and keeps the result in ferridriver's
  cache, under a digest of the description and the version of the program. With that record the answers are `Yes`; another
  version or another description has none.
- `browsers check` prints the `lacks` to add and those listed without need. It does not edit the configuration.
- A config file gains no power: `executablePath`, `webServer` and `instanceArgsCommand` start programs already.
  A page or a script cannot add a product.

## Recognising a browser that is running

`At` and `Grid` need a product: the one that the caller named, else the first whose `told_by` fits what the browser said
(`revision` starts with `blood-browser `, `moliVersion` is there, `browserName` is an alias), else the usual one of the
protocol, `Unverified`. `Product::recognise` is that function. What fits a `told_by` comes before what the caller named, since
`chromium().connectOverCDP` reaches a blood-browser too and nothing else says so of itself. A mere name comes after it:
Lightpanda goes by Chrome's. Obscura says that it is Chrome and cannot be
recognised, so it is attached to as `browserType('obscura').connect(url)`.

## Conformance

The suite is the end-to-end suite that exists. Tests say what they need in place of naming browsers. The needs of a file, of
the blocks around a test and of the test add up, and each is an annotation of the result. The runner knows before
a browser starts what most of them come to: the product, the protocol, the host and the launch options say it. What only the running
browser tells is asked of its session, before the test has a page.

A test that looks at a refusal, or goes another way without a feature, runs everywhere and asks `browser.supports()`.
The name of a browser stays in a test for a fault of that browser alone, or of its protocol, that no call reports. For each browser:

- A test whose needs are lacking is `not offered`, with the sentence of the refusal as the reason, which is counted apart from `skipped`.
- A feature is **yes** when every test that needs it passes, **partly** with the count when some do, **no** when lacking.
- A failing test without a lack to explain it means that the description claims too much, and fails the run.
- Every lack is asked for once and must give the typed error. The suite then sends the command anyway: a
  browser that does it after all is described as less than it is.
- Every deviation's test runs without the workaround as well, to see whether it is still needed.
- `control-port.py` runs against every browser with a port. One that a page can get into has no level.

A browser has a level when it lacks nothing of that level and those below, and all tests that need nothing above it pass.
Level 5 is what Playwright offers in the browser's family.

`baseline.py results` writes one JSON for each browser. `cargo gate generate` turns those files into
`levels.json`, compiled into `ferridriver-product`, and into `site/docs/concepts/support.md`, with the version, the
system and the date of each column. CI fails when either is out of date, and nobody writes a level by hand. CI
holds Chromium, Firefox over both protocols and WebKit to level 5 on every change, the others to their recorded level once a day.

## Ports

A pipe has two ends and both are ours. Anything that listens can be reached by others: a page in any browser on the
machine, and every local user.

| Listens | A hostile page | Another local user | What the host layer does |
|---|---|---|---|
| Chromium with a pipe, blood-browser, Juggler, WebKit, Moli | cannot | cannot | the default route |
| Chromium with a port (`transport = "ws"`, `launchServer`) | refused: Origin and Host are checked, and the path is random | reads `/json/version` and owns the browser | never picked by itself; `launchServer` gives out our own relay with a secret in its path |
| Lightpanda | refused since 1.0.4. The path is `/` in every launch. 0.3.6 was open; 0.3.7 still answered a rebound name | gets a browser of its own, running as us | `oldest_safe = 1.0.4` |
| Obscura | refused; the path is fixed | refused with a token | `Guard::Token`, 32 random bytes for each launch |
| Moli with a port | refused since 1.1.21. Up to 1.1.20 any page got in (GHSA-f8v6-r4j4-f7r7) | gets in | not used: it has a pipe; `oldest_safe = 1.1.21` |
| Firefox over BiDi, Ladybird's service, safaridriver | refused by the first two; safaridriver was not tried | may ask for a session while there is none | one session at a time where the browser allows it; `Guard::Pages` |
| Chrome on Android through `adb forward` | refused by Chrome | gets in, through our forward | forwarded to a Unix socket in a directory of mode 0700, in place of a TCP port; Windows keeps the port |
| Appium and WebDriverAgent | Appium's own checks | gets in | bound to loopback; named by doctor |
| ferridriver's own listeners | refused by `Callers` | need the secret | as they are; relays use the same type |

Attacked with `scripts/universal/control-port.py` on Linux: Chromium 159, Lightpanda 1.0.11, Firefox 162 over BiDi and
Ladybird 2026.53.1. Each refused a stranger's `Origin`, `Origin: null`, a rebound name, and a session asked for by a
`text/plain` POST. Chromium, Lightpanda and Firefox let a client without an `Origin` in, which is what another local user is.
Safari and Android were not attacked for this.

Rules that follow:

1. A route names its guard. `None` is refused when the description is read, so a browser from configuration cannot be
   driven over an open port by omission. `"pages"` is a claim, and `browsers check` attacks the port to hold it.
2. The order of the routes is pipe, token, port. Only the caller changes it.
3. A version below `oldest_safe` is refused before it starts, with the reason and the command that updates it. The version of a
   browser that we installed is in its directory name. Of any other it is asked once and remembered by path, size and
   time, so a start does not grow.
4. A local user cannot be kept off a loopback port by us. A relay in front leaves the browser's own port open, and a network namespace
   takes away the browser's network. So `Guard::Pages` on a machine with several people is a warning in doctor.

## The targets

| Target | Product and route | Host | Lacks, beyond its protocol | New core code |
|---|---|---|---|---|
| Chrome, Edge, the shell | `chromium`, CDP by pipe | here | the shell: window, extensions | none |
| Playwright's Firefox | `firefox`, Juggler | here | | none |
| Mozilla's Firefox | channel `moz-firefox`, BiDi | here | | none |
| WebKit | `webkit` | here | | none |
| Safari | `safari`, Classic | here | `launch.headless`, `parallelSessions` | none |
| Ladybird | `ladybird`, BiDi, then Classic | here | `launch.args`, `launch.proxy` | none |
| Lightpanda | `lightpanda`, CDP by socket | here | window, screencast, throttling, media, coverage, time zone | none |
| blood-browser | `blood-browser`, CDP by pipe | here | what its 17 failures show, once sorted into lacks and bugs | none |
| Chrome on Android, a WebView | `chromium`, CDP | Android | contexts, window | none |
| Safari on iOS | `safari`, Classic | simulator | wheel, resizing, contexts | none |
| A grid | recognised by `browserName` | grid | what the capabilities say | none |

### Four browsers that nobody compiled in

Obscura and Moli were read, not run, for this: Obscura 0.3.0 and Moli 1.1.38. What a source does not settle stays
`Unverified` until the suite has run.

**Obscura**, as it would be shipped. It is the plain build with rendering, never the stealth one.

```rust partial
pub const OBSCURA: Description = Description {
  name: t("obscura"), title: t("Obscura"), aliases: l(&[]),
  family: Family::Own,
  routes: l(&[Route {
    protocol: Protocol::Cdp,
    link: Link::Socket {
      ready: Ready::JsonFile { arg: t("--ready-file"), port: t("port"), path: t("websocket_path") },
      path: t("/devtools/browser"),
    },
    guard: Guard::Token { env: t("OBSCURA_CDP_TOKEN") },
    launch: Launch {
      args: l(&[
        always(&["--allow-private-network", "serve", "--host", "127.0.0.1", "--port", "0", "--quiet"]),
        when(When::Profile, &["--storage-dir", "{profile}"]),
        when(When::Proxy, &["--proxy", "{proxy}"]),
        unless("--max-connections", &["--max-connections", "128"]),
      ]),
      env: l(&[]),
      headless: Mode::Only,
      credentials: Credentials::Relay,
      ends_by: Ends::Kill,                     // Browser.close answers and does nothing
      hook: None,
    },
  }]),
  channels: l(&[]),
  find: Find { env: t("OBSCURA_PATH"), on_path: l(&["obscura"]), places: l(&[]) },
  release: Some(Release::GitHub {
    repository: t("h4ckf0r0day/obscura"),
    asset: t("obscura-{arch}-{os}.tar.gz"),
    files: l(&["obscura", "obscura-worker"]),  // the second must lie beside the first
    digests: Digests::File(t("SHA256SUMS")),
  }),
  version: VersionFrom::Command(l(&["--version"])),
  oldest_safe: None,
  told_by: l(&[]),                             // it says it is Chrome
  lacks: l(&[
    no("dialogs", "alert, confirm and prompt return at once"),
    no("popups", "window.open answers null"),
    no("fileChooser", "it never says that one opened"),
    no("downloads", "it announces none"),
    no("permissions", "it accepts them and changes nothing"),
    no("httpCredentials", "it cannot answer a challenge"),
    no("timezone", "one time zone for the whole process").instead("launch it with env OBSCURA_TIMEZONE"),
    no("geolocation", "one place for the whole process").instead("launch it with env OBSCURA_GEOLOCATION"),
    no("javaScriptEnabled", "scripts cannot be turned off"),
    no("workers", "it does not show them"),
    no("media.print", "it ignores the media type").always("screen"),
    no("media.contrast", "it ignores the value").always("no-preference"),
    no("media.forcedColors", "it ignores the value").always("none"),
    no("proxy.context", "one proxy for the whole process"),
    no("throttle.cpu", "it accepts it and changes nothing"),
    no("throttle.network", "it accepts it and changes nothing"),
    no("tracing", "it has no tracing"), no("coverage", "its Profiler domain is empty"),
    no("cpuProfile", "its Profiler domain is empty"), no("heapSnapshot", "its heap domain only collects"),
    no("metrics", "the answer is empty"), no("crashes", "it reports none"),
    no("webMcp", "it has none"), no("window", "it has no window"),
    no("launch.extensions", "it loads none"), no("launch.caCerts", "it has no switch for one"),
  ]),
  deviations: Deviations::of(&[TargetsNotPaused]),
  shared_by: 4,
};
```

**Moli**, as it would be shipped. The TOML above is the same description. Without `--layout` its geometry is invented and it has
no pictures, which is why arguments and capabilities belong in one place.

```rust partial
pub const MOLI: Description = Description {
  name: t("moli"), title: t("Moli"), aliases: l(&[]),
  family: Family::Own,
  routes: l(&[Route {
    protocol: Protocol::Cdp,
    link: Link::Pipe,
    guard: Guard::Pipe,
    launch: Launch {
      args: l(&[
        always(&["serve", "--layout", "--resource", "--remote-debugging-pipe"]),
        when(When::Profile, &["--profile-dir", "{profile}"]),
        when(When::Proxy, &["--http-proxy", "{proxy}"]),
        when(When::Bypass, &["--http-no-proxy", "{bypass}"]),
        when(When::CaCerts, &["--ca-cert", "{ca}"]),
        unless("--screencast-interval-ms", &["--screencast-interval-ms", "40"]),
      ]),
      env: l(&[]),
      headless: Mode::Only,
      credentials: Credentials::Relay,
      ends_by: Ends::Command,
      hook: None,
    },
  }]),
  channels: l(&[]),
  find: Find { env: t("MOLI_PATH"), on_path: l(&["moli"]), places: l(&[]) },
  release: Some(Release::GitHub {
    repository: t("lexmount/moli"),
    asset: t("moli-{target}.{archive}"),       // a Rust target; tar.gz, or zip on Windows
    files: l(&["moli"]),                       // inside one directory
    digests: Digests::OfAsset,                 // which GitHub keeps for each file
  }),
  version: VersionFrom::Wire(t("moliVersion")),
  oldest_safe: Some(t("1.1.21")),
  told_by: l(&[Tell::Has(t("moliVersion"))]),
  lacks: l(&[
    no("throttle.cpu", "it answers that it has none"),
    no("metrics", "the answer is empty"),
    no("window", "it has no window"),
    no("launch.extensions", "it loads none"),
  ]),
  deviations: Deviations::of(&[WebpByUs]),
  shared_by: 4,
};
```

**Quill**, invented: CDP on a port, one context for each connection, no `Fetch`, no layout, and an address that only `/json/version` tells.

```toml
[browser.products.quill]
executable = "$QUILL_HOME/bin/quill"
backend = "cdp"
transport = "ws"
args = ["--headless", "--listen", "127.0.0.1:{port}"]
profileArgs = ["--state", "{profile}"]
ready = { http = "/json/version" }
guard = "pages"
headless = "only"
endsBy = "kill"
deviations = ["contextPerConnection", "targetsNotPaused", "frameNamesMissing"]

[browser.products.quill.lacks]
"route" = "it has no Fetch domain"
"httpCredentials" = "it has no Fetch domain"
"offline" = "it has no network conditions"
"screenshot" = { why = "it draws nothing", instead = "use chromium" }
"screencast" = "it draws nothing"
"pdf" = "it draws nothing"
"input.touch" = "it has no layout"
"proxy.context" = "one proxy for the whole process"
"launch.proxy" = "it has no switch for one"
```

**Heron**, invented: BiDi alone, said on standard error, no user contexts, and it fails a subscription that names a module it does not know.

```toml
[browser.products.heron]
executable = "/opt/heron/heron"
backend = "bidi"
transport = "ws"
args = ["--remote-debugging-port", "0"]
headlessArgs = ["--headless"]
profileArgs = ["--profile", "{profile}"]
sizeArgs = ["--size", "{width}x{height}"]
ready = { line = "WebDriver BiDi listening on (ws://\\S+)" }
guard = "pages"
headless = "both"
deviations = ["eventsByName"]

[browser.products.heron.lacks]
"contexts" = "it has one user context"
"downloads" = "it announces none"
"network.bodies" = "it has no data collectors"
"media.print" = { why = "it cannot emulate the medium", always = "screen" }
```

What they asked of the design, and what changed for it:

- Obscura made `Ready::JsonFile`, `Guard::Token`, `Ends::Kill` and `VersionFrom::Command` necessary, and an
  installer that unpacks more than one file. All five are read by the launcher and the installer for any product.
- Its error codes made `Refusal::Unknown` read words alone, and its `{}` answers rule out probing.
- Quill needs `ContextPerConnection` apart from Lightpanda's other habits. Today they are one flag.
- Heron needs `EventsByName`, which is a check for the name `safari` today, and a BiDi launch that is not Firefox's:
  the launcher of `bidi/session.rs` splits into the common one and the `FirefoxProfile` hook.
- None of the four needs core code after the last step of the migration, beyond a deviation that exists for a shipped browser.

## Cost

- **At the start: nothing.** The sets are constants and are subtracted once. No message is added. A program that we
  did not install is asked for its version once, and only when its description has an `oldest_safe` and the wire does not tell.
- **For each call: one test of a bit** in a page that is in the cache already:

| One call, no protocol traffic | |
|---|---|
| Enum dispatch as today | 1.65 ns |
| with a bit in the page | 1.65 ns |
| with a bit behind the session's pointer | 1.64 ns |
| with a set of names | 6.74 ns |
| a trait object, without any check | 0.91 ns |

  The cheapest call to a browser takes tens of microseconds, so a trait object would gain nothing that can be measured.

- **For each page: the two sets**, 24 bytes.
- **Engine code.** A part of the page-side code is installed by the first call that needs it. Nothing here assumes that it
  is there when a document starts. What must run before a page's own scripts (`addInitScript`, bindings,
  mocks) is the feature `initScripts`, and Classic WebDriver lacks it.
- **Listeners.** The relay of `launchServer` and all others go through `Callers`, whose rules are not repeated here.

`baseline.py speed --against` decides, by running the build before and the build after in turns.

## Steps

Each step lands by itself with the whole gate green, `baseline.py compare` without a lost test, and `speed --against`
without "slower". What a step replaces is deleted in the same step, so there is never a second path. Sizes are
estimates from the counts in the inventory: S is below 500 changed lines, M below 1,500, L below 4,000.

| | Step | Size |
|---|---|---|
| 1 | Capabilities | L, as a series |
| 2 | Needs in the tests | M |
| 3 | Deviations | M |
| 4 | Products as data | L |
| 5 | Routes and one launcher | L, as a series |
| 6 | Hosts | L |
| 7 | Browsers from configuration | M |
| 8 | Conformance and the generated table | M |
| 9 | Obscura and Moli as descriptions | S |

**1. Capabilities.** `ferridriver-product` begins with `Feature`, `Features`, `Lack` and `Support`, filled for the
seven browsers. Commit by commit, group by group of the refusal table, over sets that begin full.
Files: `ferridriver-error/src/lib.rs`, `backend/any_page.rs`, `any_browser.rs`, `webdriver/capabilities.rs`,
`cdp/page_emulation.rs`, `page/*`, `browser.rs`, `coverage.rs`, `backend/refusal.rs`, both bindings, `doctor.rs`,
`ferridriver-mcp/src/server/handler.rs`.
Proven by: a test over all pairs of protocol and feature; one test for each lack; the suite as before.
Deleted: 130 free-text refusals, `unavailable!`, `chromium_only`, `supports_isolated_contexts`.
Breaks: the wording of refusals, the shape of `FerriError::Unsupported`; some calls that did nothing are refused.

**2. Needs in the tests.** `needs` in the runner, both macros and BDD; results by feature.
Files: `browser_host/conditions.rs`, `ferridriver-test-macros/src/condition.rs`, `tests/e2e`, the typings.
Proven by: the same number of tests run in each browser as before, name by name, with `baseline.py compare`.
Deleted: the two lists of conditions, `hasChromiumFeatures`, names in 199 lines of the suite.
Breaks: nothing. `skip = "firefox"` and `browserName` stay for users.

**3. Deviations.** Files: `backend/cdp/*`, `bidi/session.rs`, `webdriver/{page,browser,capabilities}.rs`,
`page/navigation.rs`, `frame/eval.rs`, `docs/backend-quirks.md`.
Proven by: a test for each deviation, which is run without it as well; Lightpanda and blood-browser lose no test.
Deleted: `CdpFlavor`, `is_lightpanda`, `BID-STARTUP`, `SAFARI_EVENTS`.
Breaks: nothing.

**4. Products as data.** Done: names, aliases, channels, finding, installing, recognising.
Files: `options/launch.rs`, `browser_type.rs`, `state/discover.rs`, `ferridriver-install/src/*`, the config crate,
`browser_dispatch.rs`, `native_modules.rs`, the Node crate, `doctor.rs`, `install.rs`, `mcp/params.rs`.
Proven by: a test that fails when a product is named in Rust outside its description, a hook or its tests. Beside
it, finding and installing each browser on each system in CI.
Deleted: `BrowserKind`, five tables, `detect_*`, `github.rs` and `ladybird.rs` as installers of one product each.
Breaks: `BrowserKind` in Rust. In TypeScript `BrowserName` becomes an open union. A variable that names no program is an error
for every browser, a channel opens its browser or none, and `connectOverCDP` takes every browser that speaks CDP, Lightpanda
too. What the launchers still name is the list `LAUNCHERS` of the test, which step 5 empties.

**5. Routes and one launcher**, product by product: Lightpanda, blood-browser, Chromium, WebKit, Firefox twice,
Ladybird, Safari. Files: `state/launch.rs`, `state/webdriver.rs`, `cdp/{pipe,ws,lightpanda}.rs`, `bidi/session.rs`,
`webdriver/launcher.rs`, `pool.rs`, `browser_server.rs`.
Proven by: a snapshot of each browser's full command line and environment, equal before and after; `launch` in
`speed`; the port attack on every browser that listens.
Deleted: `BackendKind`, `BrowserSelection`, `lightpanda.rs`, `launch_with_own_launcher`, four copies of "spawn, wait for the line, end".
Breaks: `BackendKind` in Rust; `backend = "cdp-pipe"` and `"cdp-ws"` become `backend = "cdp"` with `transport`, and the error
says so; browsers below their `oldest_safe` are refused.

**6. Hosts.** Files: `state/{mod,launch,allocation,connect}.rs`, `device.rs`, `android.rs`, `ios.rs`, `android/api/*`,
`ferridriver-config/src/browser/*`, `ferridriver-test/src/remote.rs`, `ferridriver-mcp/src/tools/*`.
Proven by: the managed Android and iOS suites, `connection-options`, a Selenium grid in CI, a hostile client against the
forwarded socket.
Deleted: `ConnectMode`, `DeviceTarget`, the search for `"Android"` in user agents.
Breaks: `ConnectMode` in Rust. No configuration key changes.

**7. Browsers from configuration.** `[browser.products]`, `browserType(name)`, `ferridriver browsers`, the MCP schema
made from the known names.
Proven by: a test that describes Lightpanda and blood-browser in TOML under other names and gets the same results as the
shipped ones, after `install` fetched both; each error of a bad description, and of a release with a wrong digest, without
one, with a path out of the cache or without a build for the machine, which leaves nothing on disk.
Deleted: the fixed `Browser` enum of the CLI and the lists of names in the config crate.
Breaks: nothing.

**8. Conformance and the generated table.** `browsers check`, the record in the cache, `levels.json`, `support.md`.
Proven by: a generated file that CI compares; a fixture browser that claims too much and one that claims too little.
Deleted: the hand-written tables in `site/docs/concepts/backends.mdx`.
Breaks: nothing.

**9. Obscura and Moli as descriptions.** No file in core may change here but the list of descriptions. If one must, the
design is wrong and is mended first.

Steps 3 to 6 touch the launcher and the CDP backend. Nobody else may work there meanwhile.

## Decided, and why

- **Data for products, not a trait.** Selenium and Playwright have code for each browser. That invites more of it, and a
  browser from configuration cannot implement a trait.
- **One description type for shipped and configured browsers.** Two would be the second path that this is meant to
  end.
- **Shipped descriptions in Rust, not TOML.** A typing error then shows when we compile.
- **Say what is lacking, not what is there.** The description of a good browser is short, and a new feature in a
  protocol reaches every browser at once, `Unverified`. The cost is that a silent browser is believed until the suite
  has run.
- **No probing at the start.** It costs a round trip for each command, and answers lie.
- **The set never changes after the start.** Taking a feature out when a browser refuses it would make `supports` depend on what
  was called before, and needs an atomic in the path of each call.
- **A bit set, not names or a trait object.** The numbers are above.
- **A leaked description, not `Arc`.** `BrowserType` stays `Copy`. What leaks is bounded by the number of different
  descriptions.
- **One list of conditional arguments**, not a field for each purpose. Order matters on a command line, and Lightpanda's launcher needs no code.
- **The config keys stay `backend` and `transport`.** `protocol` would be the better word, but not worth a break.
- **A container has no host of its own.** It is a command in front of a process, and nothing would differ.
- **No plugins for protocols.** Every newcomer speaks one of the five.
- **A bare port on a machine with several people is a warning in doctor**, not a refusal. Lightpanda, Firefox over BiDi and
  Ladybird have nothing better, and a refusal would take them from everybody.
- **Obscura and Moli are shipped once each reaches level 2.** Shipping means that we answer for their digests and safe
  versions. Until then their TOML is in the documentation.
- **A pipe before a token before a port**, always. No relay in front of a foreign port, since that leaves the port open.

## Risks

- **A description that claims too much** is as bad as today, with more confidence. That is why a configured browser is
  `Unverified`, and why the shipped record has a version.
- **Things easily lost**, which the tests beside them hold: `ContextPages` reads a context's options without the lock of the
  state (`tests/e2e/base-url-globs.test.ts`), and Chrome's pause pattern is made from the glob's `resolved` form
  (`pause_pattern_tests`, `tests/e2e/route-mock-kinds.test.ts`).
- **Light browsers move weekly.** The daily run shows a change either way.
- **Noise.** Two runs on one machine differ by more than a step should cost, so `speed` runs both builds in turns.
  Three rounds called one binary 6% faster than itself, so a verdict needs nine or more.
