//! What each browser and each protocol does not have.

use crate::Feature::{
  Annotate, BeforeUnload, CaCerts, CancelDownload, CdpSession, ClientCertificates, ColorScheme, ContextProxy, Contexts,
  Contrast, Coverage, CpuProfile, CpuThrottling, Crashes, Dialogs, Extensions, ForcedColors, Gc, Headed, Headless,
  HeapSnapshot, HoldHover, IgnoreDefaultArgs, JavaScriptEnabled, LaunchArgs, LaunchProxy, LaunchServer, Metrics,
  Mobile, NetworkThrottling, OmitBackground, ParallelSessions, Pdf, PdfPages, PrintMedia, Profile, ReducedMotion,
  Screencast, SecondaryButton, ServiceWorkers, Timezone, Tracing, Viewport, WebKitSession, WebSockets, Wheel, Window,
  Workers, WorkersEvaluate,
};
use crate::{Lack, always, no, no_but};

const USE_CHROMIUM: &str = "use Chromium";
const ONLY_DEVTOOLS: &str = "only the Chrome DevTools Protocol has it";
const NO_SWITCHES: &str = "ferridriver gives it no switches that could be left out";
const ADD_CA: &str = "add the authority to those of the system, or set ignoreHTTPSErrors";

/// What no browser does over anything else than the Chrome `DevTools` Protocol.
const ONLY_CDP: &[Lack] = &[
  no_but(
    CdpSession,
    "it does not speak the Chrome DevTools Protocol",
    USE_CHROMIUM,
  ),
  no_but(Tracing, ONLY_DEVTOOLS, USE_CHROMIUM),
  no_but(Coverage, ONLY_DEVTOOLS, USE_CHROMIUM),
  no_but(
    CpuProfile,
    "the profile is one of V8, which it does not run",
    USE_CHROMIUM,
  ),
  no_but(HeapSnapshot, "the format is V8's, which it does not run", USE_CHROMIUM),
  no_but(Metrics, ONLY_DEVTOOLS, USE_CHROMIUM),
  no_but(CpuThrottling, ONLY_DEVTOOLS, USE_CHROMIUM),
  no_but(NetworkThrottling, ONLY_DEVTOOLS, USE_CHROMIUM),
  no_but(ServiceWorkers, "it tells nothing of them", USE_CHROMIUM),
  no_but(HoldHover, ONLY_DEVTOOLS, USE_CHROMIUM),
  no(IgnoreDefaultArgs, NO_SWITCHES),
];

const NO_CLIENT_CERTIFICATES: Lack = no_but(
  ClientCertificates,
  "no protocol hands a browser the key of a certificate",
  "make the request with request.newContext({ clientCertificates })",
);

const NO_WEBKIT_SESSION: Lack = no_but(
  WebKitSession,
  "it does not speak WebKit's inspector protocol",
  "use webkit",
);

pub const CHROMIUM: &[Lack] = &[];

pub const FIREFOX: &[Lack] = &[
  no_but(
    OmitBackground,
    "it draws no page without its background",
    "use Chromium or WebKit",
  ),
  no_but(Extensions, "the option installs extensions of Chromium", USE_CHROMIUM),
];

pub const WEBKIT: &[Lack] = &[
  no_but(Extensions, "the option installs extensions of Chromium", USE_CHROMIUM),
  no_but(CaCerts, "it cannot be told to trust an authority", ADD_CA),
  no_but(LaunchServer, "its pipe takes one client", "serve Chromium or Firefox"),
];

pub const SAFARI: &[Lack] = &[
  no(Headless, "it always has a window"),
  no(LaunchArgs, "safaridriver starts it and passes no arguments on"),
  no(IgnoreDefaultArgs, NO_SWITCHES),
  no(Profile, "it always starts with a clean profile of its own"),
  no_but(
    LaunchProxy,
    "it takes the proxy of the system",
    "set the proxy in the system's settings",
  ),
  no_but(Extensions, "the option installs extensions of Chromium", USE_CHROMIUM),
  no_but(CaCerts, "it cannot be told to trust an authority", ADD_CA),
  no(LaunchServer, "safaridriver takes one client"),
  no_but(Pdf, "safaridriver does not print", USE_CHROMIUM),
  no_but(PdfPages, "safaridriver does not print", USE_CHROMIUM),
  no_but(
    ParallelSessions,
    "safaridriver runs one session at a time",
    "run with one worker",
  ),
];

pub const LADYBIRD: &[Lack] = &[
  no(LaunchArgs, "its WebDriver service starts it and passes no arguments on"),
  no(IgnoreDefaultArgs, NO_SWITCHES),
  no(LaunchProxy, "its WebDriver service starts it and takes no proxy"),
  no_but(Extensions, "the option installs extensions of Chromium", USE_CHROMIUM),
  no_but(CaCerts, "it cannot be told to trust an authority", ADD_CA),
  no(LaunchServer, "its WebDriver service takes one client"),
];

pub const LIGHTPANDA: &[Lack] = &[
  no_but(Headed, "it has no windows", "leave headless out"),
  no(IgnoreDefaultArgs, NO_SWITCHES),
  no_but(Extensions, "it runs none", USE_CHROMIUM),
  no_but(CaCerts, "it cannot be told to trust an authority", ADD_CA),
  no(LaunchServer, "each context needs a connection of its own"),
  always(ColorScheme, "its pages always see the light scheme", "light"),
  always(ReducedMotion, "its pages always see no preference", "no-preference"),
  always(ForcedColors, "its pages always see none", "none"),
  always(Contrast, "its pages always see no preference", "no-preference"),
  always(PrintMedia, "its pages are always on a screen", "screen"),
  no_but(
    Timezone,
    "it has one time zone for the whole browser",
    "launch it with args [\"--timezone\", \"<zone>\"]",
  ),
  no_but(NetworkThrottling, "it has no network conditions", USE_CHROMIUM),
  no_but(Crashes, "it does not tell of them", USE_CHROMIUM),
  no_but(Coverage, "it does not count what runs", USE_CHROMIUM),
  no(Window, "it has no windows"),
  no_but(
    Annotate,
    "it draws the text of a page and not how it looks",
    USE_CHROMIUM,
  ),
  no_but(OmitBackground, "its pictures are always opaque", USE_CHROMIUM),
  no_but(Screencast, "it sends no frames", USE_CHROMIUM),
  no_but(PdfPages, "it prints everything on one page", USE_CHROMIUM),
  no_but(WebSockets, "it does not tell of them", USE_CHROMIUM),
  no_but(
    Mobile,
    "it has no layout of a phone",
    "leave isMobile out: deviceScaleFactor and hasTouch work",
  ),
  no_but(
    Dialogs,
    "it closes a dialog before anybody can answer",
    "send LP.handleJavaScriptDialog in a CDP session before the dialog opens",
  ),
  no_but(Workers, "it does not tell of them", USE_CHROMIUM),
  no_but(WorkersEvaluate, "it does not tell of them", USE_CHROMIUM),
  no_but(ServiceWorkers, "it runs none", USE_CHROMIUM),
  no(CancelDownload, "it tells of a download once all of it is there"),
  no_but(JavaScriptEnabled, "it does not turn scripts off", USE_CHROMIUM),
  no(BeforeUnload, "it closes a page without asking it"),
  no_but(Tracing, "it has no tracing", USE_CHROMIUM),
  no_but(CpuProfile, "it has no profiler", USE_CHROMIUM),
  no_but(HeapSnapshot, "it writes none", USE_CHROMIUM),
  no_but(Gc, "it collects no garbage on request", USE_CHROMIUM),
  no_but(CpuThrottling, "it does not slow scripts down", USE_CHROMIUM),
];

pub const BLOOD_BROWSER: &[Lack] = &[
  no_but(Headed, "it has no windows", "leave headless out"),
  no(Window, "it has no windows"),
  no_but(Extensions, "it runs none", USE_CHROMIUM),
  no_but(CaCerts, "it cannot be told to trust an authority", ADD_CA),
  no_but(CpuProfile, "it has no profiler", USE_CHROMIUM),
  no_but(
    CpuThrottling,
    "it takes the command and runs on as fast as before",
    USE_CHROMIUM,
  ),
];

/// What no browser does over a protocol.
pub mod over {
  use super::{ADD_CA, FIREFOX_TOO, NO_CLIENT_CERTIFICATES, NO_WEBKIT_SESSION, ONLY_CDP, USE_CHROMIUM};
  use crate::Feature::{
    BeforeUnload, Bindings, BlockServiceWorkers, BypassCsp, CaCerts, CancelDownload, ColorScheme, Console,
    ContextProxy, Contexts, Contrast, CookiesAnyDomain, Crashes, Device, Downloads, FileChooser, ForcedColors,
    FullPage, Gc, Geolocation, Headers, HttpCredentials, InitScripts, JavaScriptEnabled, LaunchServer, LiveContext,
    Locale, Mobile, NetworkBodies, NetworkEvents, Offline, OmitBackground, Pdf, PdfPages, Permissions, PrintMedia,
    ReducedMotion, Referer, ReportsUserAgent, Route, Screen, Screencast, Timezone, UserAgent, WebSockets, Window,
    Workers, WorkersEvaluate,
  };
  use crate::{Lack, no, no_but};

  pub const CDP: &[&[Lack]] = &[&[NO_WEBKIT_SESSION, NO_CLIENT_CERTIFICATES]];

  pub const JUGGLER: &[&[Lack]] = &[
    ONLY_CDP,
    &[
      NO_WEBKIT_SESSION,
      NO_CLIENT_CERTIFICATES,
      no_but(
        Pdf,
        "Playwright's build of it does not print",
        "use Chromium, or Firefox with the channel moz-firefox",
      ),
      no_but(
        PdfPages,
        "Playwright's build of it does not print",
        "use Chromium, or Firefox with the channel moz-firefox",
      ),
      no_but(
        Window,
        "ferridriver does not reach its window",
        "use Chromium, or Firefox with the channel moz-firefox",
      ),
      no_but(
        LaunchServer,
        "its pipe takes one client",
        "launch the server with the channel moz-firefox",
      ),
    ],
  ];

  pub const WEBKIT: &[&[Lack]] = &[
    ONLY_CDP,
    &[
      NO_CLIENT_CERTIFICATES,
      no_but(Pdf, "its protocol does not print", USE_CHROMIUM),
      no_but(PdfPages, "its protocol does not print", USE_CHROMIUM),
      no_but(
        Window,
        "ferridriver does not reach its window",
        "use Chromium or Firefox",
      ),
    ],
  ];

  pub const BIDI: &[&[Lack]] = &[
    ONLY_CDP,
    &[
      NO_WEBKIT_SESSION,
      NO_CLIENT_CERTIFICATES,
      no(CancelDownload, "WebDriver BiDi has no command that stops one"),
      no_but(BypassCsp, "WebDriver BiDi does not set the policy aside", FIREFOX_TOO),
      no_but(
        Mobile,
        "WebDriver BiDi has no layout of a phone",
        "leave isMobile out: deviceScaleFactor and hasTouch work",
      ),
      no_but(Gc, "WebDriver BiDi does not collect garbage", FIREFOX_TOO),
      no_but(Crashes, "WebDriver BiDi does not tell of them", USE_CHROMIUM),
      no_but(WebSockets, "WebDriver BiDi does not tell of them", FIREFOX_TOO),
      no_but(CaCerts, "WebDriver BiDi takes no authority to trust", ADD_CA),
    ],
  ];

  const NO_COMMAND: &str = "Classic WebDriver has no command for it";

  pub const WEBDRIVER: &[&[Lack]] = &[
    ONLY_CDP,
    &[
      NO_WEBKIT_SESSION,
      NO_CLIENT_CERTIFICATES,
      no_but(
        Contexts,
        "a session has one context",
        "use the default context, or a session for each",
      ),
      no_but(
        FileChooser,
        "Classic WebDriver tells nothing",
        "set the files on the input",
      ),
      no(InitScripts, "Classic WebDriver runs no script before those of a page"),
      no(Bindings, "Classic WebDriver has no way from a page to the caller"),
      no_but(Console, "Classic WebDriver tells nothing", USE_CHROMIUM),
      no_but(Workers, "Classic WebDriver tells nothing", USE_CHROMIUM),
      no_but(WorkersEvaluate, "Classic WebDriver reaches no worker", USE_CHROMIUM),
      no_but(NetworkEvents, "Classic WebDriver tells nothing", USE_CHROMIUM),
      no_but(
        NetworkBodies,
        "Classic WebDriver tells nothing",
        "fetch the address with page.request",
      ),
      no_but(WebSockets, "Classic WebDriver tells nothing", USE_CHROMIUM),
      no(Route, "Classic WebDriver does not stop a request"),
      no(Headers, NO_COMMAND),
      no(Offline, NO_COMMAND),
      no(HttpCredentials, NO_COMMAND),
      no_but(
        ContextProxy,
        "a session has one context",
        "launch the browser with a proxy",
      ),
      no_but(
        CookiesAnyDomain,
        "Classic WebDriver reaches the cookies of the site a page is on",
        "go to that site first",
      ),
      no_but(Downloads, "Classic WebDriver tells nothing", USE_CHROMIUM),
      no_but(CancelDownload, "Classic WebDriver tells nothing", USE_CHROMIUM),
      no(Permissions, NO_COMMAND),
      no(Geolocation, NO_COMMAND),
      no(UserAgent, NO_COMMAND),
      no(Locale, NO_COMMAND),
      no(Timezone, NO_COMMAND),
      no(JavaScriptEnabled, NO_COMMAND),
      no(BypassCsp, NO_COMMAND),
      no(
        BlockServiceWorkers,
        "Classic WebDriver runs no script before those of a page",
      ),
      no(Referer, "Classic WebDriver sends no headers of the caller"),
      no(BeforeUnload, "Classic WebDriver closes a page without asking it"),
      no_but(
        FullPage,
        "Classic WebDriver draws what is in view",
        "give the page a larger viewport",
      ),
      no(Device, "Classic WebDriver resizes a window and no more"),
      no(Mobile, "Classic WebDriver resizes a window and no more"),
      no(Screen, "Classic WebDriver resizes a window and no more"),
      no(ColorScheme, NO_COMMAND),
      no(ReducedMotion, NO_COMMAND),
      no(ForcedColors, NO_COMMAND),
      no(Contrast, NO_COMMAND),
      no(PrintMedia, NO_COMMAND),
      no(Screencast, "Classic WebDriver sends no frames"),
      no(OmitBackground, "Classic WebDriver draws the background"),
      no(Gc, NO_COMMAND),
      no(Crashes, "Classic WebDriver tells nothing"),
      no_but(
        ReportsUserAgent,
        "Classic WebDriver does not tell",
        "read navigator.userAgent in a page",
      ),
      no(LiveContext, "a session keeps what it was made with"),
      no_but(CaCerts, "Classic WebDriver takes no authority to trust", ADD_CA),
    ],
  ];
}

const FIREFOX_TOO: &str = "use Firefox without a channel, or Chromium";

/// What Firefox does not do over `WebDriver` `BiDi`, where another browser may.
pub const FIREFOX_OVER_BIDI: &[Lack] = &[
  no_but(
    WorkersEvaluate,
    "it tells of a worker and runs no script in it",
    FIREFOX_TOO,
  ),
  no_but(
    JavaScriptEnabled,
    "its WebDriver BiDi does not turn scripts off",
    FIREFOX_TOO,
  ),
];

/// What a browser without a window of its own lacks.
pub const WITHOUT_WINDOW: Lack = no_but(Window, "it was started without one", "launch it with headless: false");

/// What Chrome lacks on a phone.
pub const CHROME_ON_A_DEVICE: &[Lack] = &[
  no_but(Contexts, "Chrome on Android has one context", "use the default context"),
  no_but(
    ContextProxy,
    "Chrome on Android has one context",
    "set the proxy on the device",
  ),
  no(Window, "a phone has no windows"),
];

/// What a browser over `BiDi` lacks that knows no user contexts.
pub const WITHOUT_USER_CONTEXTS: &[Lack] = &[
  no_but(Contexts, "it has no user contexts", "use the default context"),
  no_but(
    ContextProxy,
    "it has no user contexts",
    "launch the browser with a proxy",
  ),
];

const LAUNCHED: &str = "launch it with ferridriver in place of connecting to it";
const NO_RIGHTS: &str =
  "WebDriver BiDi has no command for it, and only a Firefox that ferridriver launched lets it in by another way";

/// What a browser over `BiDi` lacks that somebody else started.
pub const ONLY_WHERE_LAUNCHED: &[Lack] = &[
  no_but(PrintMedia, NO_RIGHTS, LAUNCHED),
  no_but(ReducedMotion, NO_RIGHTS, LAUNCHED),
  no_but(ForcedColors, NO_RIGHTS, LAUNCHED),
  no_but(Contrast, NO_RIGHTS, LAUNCHED),
  no_but(Window, NO_RIGHTS, LAUNCHED),
];

const ITS_SCREEN: &str = "a page fills the screen of the device";

/// What a session lacks whose window keeps its size.
pub const FIXED_WINDOW: &[Lack] = &[no(Viewport, ITS_SCREEN)];

/// What Safari lacks on an iPhone or an iPad.
pub const SAFARI_ON_A_DEVICE: &[Lack] = &[
  no(Viewport, ITS_SCREEN),
  no_but(
    Wheel,
    "a finger scrolls, and a device has no wheel",
    "swipe with the touchscreen",
  ),
  no(SecondaryButton, "a finger has one button"),
];
