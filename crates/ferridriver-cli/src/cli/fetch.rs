//! `ferridriver fetch` arguments.

use std::path::PathBuf;

use clap::{Args, ValueEnum};

/// One thing to answer with for each page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, ValueEnum)]
pub(crate) enum Output {
  /// What a person can see, as Markdown.
  #[value(alias = "md")]
  Markdown,
  /// What a person can see, as text.
  Text,
  /// The document as it is after its scripts ran, shadow trees included.
  Html,
  /// The links, with their text and the part of the page they are in.
  Links,
  /// The images, with their names.
  Images,
  /// The tables, as rows of text.
  Tables,
  /// The tables, as comma-separated values.
  Csv,
  /// Title, description, dates, `OpenGraph`, JSON-LD, microdata, feeds.
  Metadata,
  /// The forms and their fields.
  Forms,
  /// Every text a person can see and everything they can act on, as an outline with roles.
  Aria,
  /// The page printed.
  Pdf,
  /// A picture of the page.
  Screenshot,
}

/// How links are written in Markdown.
#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum Links {
  /// `[text](url)`.
  Inline,
  /// `[text][1]`, with the URLs at the end.
  Reference,
  /// The text alone.
  None,
}

/// What to do about a banner that asks for consent to cookies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum Consent {
  /// Leave it as it is.
  Keep,
  /// Press its button that declines.
  Reject,
  /// Press its button that agrees.
  Accept,
}

/// When a page is ready to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum Ready {
  /// Loaded, its requests for data answered, and no longer changing.
  Settled,
  Load,
  Domcontentloaded,
  Networkidle,
}

#[expect(
  clippy::struct_excessive_bools,
  reason = "clap derives one independent `--flag` per bool; folding them into enums would change the command line"
)]
#[derive(Args)]
pub(crate) struct FetchArgs {
  #[command(flatten)]
  pub config: super::ConfigSource,

  /// Pages to read. `https://` unless told otherwise, `http://` for this machine.
  pub urls: Vec<String>,

  /// More pages from a file, one on each line, or from standard input with `-`.
  /// Lines that start with `#` are left out.
  #[arg(long, value_name = "FILE")]
  pub urls_file: Option<PathBuf>,

  /// What to answer with, comma-separated: all of it comes from one visit.
  #[arg(
    long = "as",
    value_enum,
    value_delimiter = ',',
    value_name = "OUTPUT",
    default_values_t = [Output::Markdown],
    help_heading = "Output"
  )]
  pub outputs: Vec<Output>,

  /// Typed data as well: a selector for each field, or a JSON Schema whose properties
  /// name one. JSON, or `@FILE`.
  #[arg(long, value_name = "SPEC", help_heading = "Output")]
  pub extract: Option<String>,

  /// With `--extract`, the link or button that leads to the next page of a list.
  #[arg(long, value_name = "SELECTOR", requires = "extract", help_heading = "Output")]
  pub next: Option<String>,

  /// With `--next`, how many pages at most.
  #[arg(
    long,
    value_name = "N",
    requires = "next",
    default_value_t = 10,
    help_heading = "Output"
  )]
  pub pages: usize,

  /// Only what the page is about, without menus, footers, banners and comments.
  #[arg(long, help_heading = "Output")]
  pub main: bool,

  /// Only this element.
  #[arg(long, value_name = "SELECTOR", help_heading = "Output")]
  pub selector: Option<String>,

  /// How links are written in Markdown.
  #[arg(long, value_enum, default_value_t = Links::Inline, help_heading = "Output")]
  pub links: Links,

  /// Leave images out of Markdown.
  #[arg(long, help_heading = "Output")]
  pub no_images: bool,

  /// Include the bodies of closed `<details>`.
  #[arg(long, help_heading = "Output")]
  pub collapsed: bool,

  /// End Markdown and text after this many characters, between blocks.
  #[arg(long, value_name = "N", help_heading = "Output")]
  pub max_chars: Option<usize>,

  /// Take the Markdown a site offers, when it does, instead of converting the page.
  #[arg(long, conflicts_with_all = ["selector", "main"], help_heading = "Output")]
  pub prefer_markdown: bool,

  /// Write to a file, or into a directory: one file for each page and output.
  #[arg(short = 'o', long, value_name = "PATH", help_heading = "Output")]
  pub output: Option<PathBuf>,

  /// Append a line of JSON for each page to this file, and leave out the pages that are
  /// already there without an error.
  #[arg(long, value_name = "FILE", conflicts_with = "output", help_heading = "Output")]
  pub resume: Option<PathBuf>,

  /// Print the whole page on one sheet as tall as it is.
  #[arg(long, help_heading = "Output")]
  pub single_page: bool,

  /// Picture the whole page rather than what fits the window.
  #[arg(long, help_heading = "Output")]
  pub full_page: bool,

  /// When a page is ready to be read.
  #[arg(long, value_enum, default_value_t = Ready::Settled, help_heading = "Loading")]
  pub wait_until: Ready,

  /// Wait for this element too.
  #[arg(long, value_name = "SELECTOR", help_heading = "Loading")]
  pub wait_for: Option<String>,

  /// Scroll to the end first, for what loads on the way, up to this many screens.
  #[arg(
    long,
    value_name = "SCREENS",
    num_args = 0..=1,
    require_equals = true,
    default_missing_value = "50",
    help_heading = "Loading"
  )]
  pub scroll: Option<usize>,

  /// What to do about a banner that asks for consent to cookies.
  #[arg(long, value_enum, default_value_t = Consent::Keep, help_heading = "Loading")]
  pub consent: Consent,

  /// How long a page may take, in milliseconds.
  #[arg(long, value_name = "MS", default_value_t = 30_000, help_heading = "Loading")]
  pub timeout: u64,

  /// Load everything. By default a page read as text is spared its images, media, fonts
  /// and known trackers.
  #[arg(long, help_heading = "Loading")]
  pub load_all: bool,

  /// Turn off the page's scripts.
  #[arg(long, conflicts_with_all = ["scroll", "consent", "session"], help_heading = "Loading")]
  pub no_js: bool,

  /// Pages at a time.
  #[arg(short = 'j', long, value_name = "N", help_heading = "Many pages")]
  pub concurrency: Option<usize>,

  /// How often to try a page again that failed to load or was told to wait.
  #[arg(long, value_name = "N", default_value_t = 2, help_heading = "Many pages")]
  pub retries: u32,

  /// Pages of one host at a time.
  #[arg(long, value_name = "N", default_value_t = 4, help_heading = "Many pages")]
  pub per_host: usize,

  /// Time between two pages of one host, in milliseconds. A `Crawl-delay` in its
  /// robots.txt counts when it is longer.
  #[arg(long, value_name = "MS", default_value_t = 0, help_heading = "Many pages")]
  pub delay: u64,

  /// Read pages that robots.txt asks robots not to, at the pace set here alone.
  #[arg(long, help_heading = "Many pages")]
  pub ignore_robots: bool,

  /// Send this header with every request, as `Name: value`. Repeatable.
  #[arg(
    short = 'H',
    long = "header",
    value_name = "HEADER",
    conflicts_with = "session",
    help_heading = "Browser"
  )]
  pub headers: Vec<String>,

  /// The browser's `User-Agent`.
  #[arg(
    short = 'A',
    long,
    value_name = "TEXT",
    conflicts_with = "session",
    help_heading = "Browser"
  )]
  pub user_agent: Option<String>,

  /// Proxy, as `http://user:password@host:port` or `socks5://host:port`.
  #[arg(long, value_name = "URL", conflicts_with = "session", help_heading = "Browser")]
  pub proxy: Option<String>,

  /// Trust the certificates of this authority, a PEM file. Repeatable. A Chromium that
  /// was running already takes none.
  #[arg(
    long = "ca-cert",
    value_name = "PATH",
    conflicts_with = "session",
    help_heading = "Browser"
  )]
  pub ca_certs: Vec<PathBuf>,

  /// Cookies and storage to start with, from `context.storageState()`.
  #[arg(long, value_name = "PATH", conflicts_with = "session", help_heading = "Browser")]
  pub storage_state: Option<PathBuf>,

  #[command(flatten)]
  pub browser: super::BrowserArgs,

  #[command(flatten)]
  pub size: super::PageSizeArgs,

  /// Read with the browser a configured `[browser]` instance names.
  #[arg(long, conflicts_with = "session", help_heading = "Browser")]
  pub instance: Option<String>,

  /// Read in a live session, with its cookies, in a page of its own.
  #[arg(long, short = 's', help_heading = "Browser")]
  pub session: Option<String>,
}
