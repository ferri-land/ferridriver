//! What a `skip`, `fixme`, `fail` or `slow` may name as the case in which it applies.

use crate::{Channel, Product};

/// One name of a condition. `!` before it and `+` between several are not part of it.
#[derive(Debug, Clone, Copy)]
pub enum Condition {
  Browser(Product),
  Channel(&'static Channel),
  Headed,
  Headless,
  Mobile,
  Touch,
  /// The color scheme of this name.
  Scheme(&'static str),
  Offline,
  BypassCsp,
  /// What the machine, the build or the run is, which has nothing to do with a browser.
  Machine,
}

use Condition::{BypassCsp, Headed, Headless, Machine, Mobile, Offline, Scheme, Touch};

/// Those that name no browser.
const OTHERS: [(&str, Condition); 15] = [
  ("linux", Machine),
  ("macos", Machine),
  ("darwin", Machine),
  ("windows", Machine),
  ("win32", Machine),
  ("headed", Headed),
  ("headless", Headless),
  ("mobile", Mobile),
  ("touch", Touch),
  ("dark", Scheme("dark")),
  ("light", Scheme("light")),
  ("offline", Offline),
  ("bypass-csp", BypassCsp),
  ("ci", Machine),
  ("debug", Machine),
];

impl Condition {
  /// Every name there is, in the order that help lists them, besides `env:NAME`, which the
  /// environment decides.
  pub fn all() -> impl Iterator<Item = (&'static str, Self)> {
    let browsers = Product::ALL.into_iter().flat_map(|product| {
      let session_name = Some(product.session_name()).filter(|name| Product::named(name).is_none());
      let names = [Some(product.name()), session_name];
      names
        .into_iter()
        .flatten()
        .map(move |name| (name, Self::Browser(product)))
    });
    let channels = Product::ALL
      .into_iter()
      .flat_map(|product| &*product.description().channels)
      .map(|channel| (&*channel.name, Self::Channel(channel)));
    browsers.chain(channels).chain(OTHERS)
  }

  #[must_use]
  pub fn named(name: &str) -> Option<Self> {
    Self::all()
      .find(|(known, _)| *known == name)
      .map(|(_, condition)| condition)
  }

  /// The names of [`Self::all`], each once: browsers may have a channel of the same name.
  #[must_use]
  pub fn names() -> Vec<&'static str> {
    let mut names = Vec::new();
    for (name, _) in Self::all() {
      if !names.contains(&name) {
        names.push(name);
      }
    }
    names
  }
}
