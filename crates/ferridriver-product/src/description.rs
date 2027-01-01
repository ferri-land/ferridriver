use crate::{Deviations, Lack, List, Protocol, Release, Text};

/// What ferridriver knows of a browser before it starts one.
#[derive(Debug, Clone)]
pub struct Description {
  /// What a user writes: `blood-browser`.
  pub name: Text,
  /// What a sentence calls it: `Firefox`.
  pub title: Text,
  /// What else it calls itself, in a version or in the capabilities of a session.
  pub aliases: List<Text>,
  /// What a `WebDriver` session with it is asked for by, where that is not its name.
  pub session_name: Option<Text>,
  pub family: Family,
  pub channels: List<Channel>,
  /// The channel that is meant where a browser without a window is asked for and no channel is.
  /// Without one on the machine it is the browser itself.
  pub headless_channel: Option<Text>,
  pub find: Find,
  /// What `ferridriver install` fetches.
  pub release: Option<Release>,
  pub version: VersionFrom,
  /// Anything below has a known hole that a web page can use.
  pub oldest_safe: Option<Text>,
  /// How one that runs already is recognised where it goes by the name of another.
  pub told_by: List<Tell>,
  pub lacks: List<Lack>,
  /// What it lacks over one protocol and not over the others.
  pub lacks_over: List<(Protocol, List<Lack>)>,
  /// How it differs from what others make of its protocols.
  pub deviations: Deviations,
  /// How it differs over one protocol and not over the others.
  pub deviations_over: List<(Protocol, Deviations)>,
  /// The protocols over which the end-to-end suite has run against it.
  pub measured: List<Protocol>,
}

/// The engine, which decides what the system has to bring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
  Chromium,
  Gecko,
  WebKit,
  /// An engine of its own, which brings what it needs.
  Own,
}

/// One of several editions of a browser.
#[derive(Debug, Clone)]
pub struct Channel {
  pub name: Text,
  pub title: Text,
  pub aliases: List<Text>,
  pub find: Find,
  pub release: Option<Release>,
  /// The protocol it is driven over in place of the browser's usual one.
  pub protocol: Option<Protocol>,
  /// Where the user's own profile may be, and with it the address of one that runs.
  pub profiles: List<Profile>,
  pub lacks: List<Lack>,
}

/// Where to look for the program. Our own cache and Playwright's come after the variables and
/// before the places.
#[derive(Debug, Clone)]
pub struct Find {
  /// Environment variables with its path, the first that is set.
  pub env: List<Text>,
  pub places: List<Place>,
  /// Whether one that runs inside a snap is passed over.
  pub skips_snaps: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
  /// A name in the directories of `PATH`.
  OnPath(Text),
  /// On Linux: an absolute path.
  Linux(Text),
  /// On macOS: below the applications of the system or of the user.
  App(Text),
  /// On Windows: below the programs of the system or of the user.
  Windows(Text),
}

/// A directory with the profile of a user, below what the system keeps those in: `~/.config`,
/// `~/Library/Application Support`, `%LOCALAPPDATA%`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
  pub linux: Text,
  pub mac: Text,
  pub windows: Text,
}

/// Who tells the version of a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionFrom {
  /// The program, called with these arguments.
  Command(List<Text>),
  /// Another program, with its arguments.
  Driver(List<Text>),
  /// The number of its build, which its directory is named after.
  Directory,
  /// This field of what it answers when it is connected to. Asking the program opens it.
  Wire(Text),
}

/// Something that only this browser says of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tell {
  Has(Text),
  Starts { field: Text, with: Text },
}

impl Tell {
  /// Whether it is in what a browser `told`, which is asked for by the name of a field.
  pub fn fits<'a>(&self, told: impl Fn(&str) -> Option<&'a str>) -> bool {
    match self {
      Self::Has(field) => told(field).is_some(),
      Self::Starts { .. } => self.rest(told).is_some(),
    }
  }

  /// What follows in the field that starts with it.
  pub fn rest<'a>(&self, told: impl Fn(&str) -> Option<&'a str>) -> Option<&'a str> {
    match self {
      Self::Has(_) => None,
      Self::Starts { field, with } => told(field)?.strip_prefix(&**with),
    }
  }
}

impl Channel {
  /// Whether `name` is its name or another for it.
  #[must_use]
  pub fn is_called(&self, name: &str) -> bool {
    self.name == name || self.aliases.iter().any(|alias| alias == name)
  }
}
