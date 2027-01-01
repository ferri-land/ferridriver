//! A browser is its description, and nothing else in Rust names one: no string with its name, its
//! channels, its variables or its address, no use of its constant, and no identifier with its name.
//!
//! What has to is in [`ALLOWED`] or [`LAUNCHERS`], name by name and with why. A name that is not
//! listed for its file fails, and so does a listed one that the file no longer has.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ferridriver_product::{Product, Source};
use proc_macro2::{Delimiter, TokenStream, TokenTree};

/// A file, or a directory that ends in a slash, the names in it, and why it has them.
struct Entry {
  path: &'static str,
  names: &'static [&'static str],
  why: &'static str,
}

const fn entry(path: &'static str, names: &'static [&'static str], why: &'static str) -> Entry {
  Entry { path, names, why }
}

/// What is about one browser alone, and is no choice between browsers.
const ALLOWED: &[Entry] = &[
  entry(
    "ferridriver/src/backend/bidi/session.rs",
    &["FIREFOX_OF_OURS", "chrome"],
    "how a session deviates by who started the browser, and a scope of scripts",
  ),
  entry(
    "ferridriver/src/backend/webdriver/",
    &[
      "SAFARI_ON_A_DESK",
      "SAFARI_ON_A_DEVICE",
      "activate_safari_tab",
      "navigate_safari_tab",
    ],
    "how a session deviates by the machine that the browser is on",
  ),
  entry(
    "ferridriver/src/backend/cdp/",
    &["chromium_server", "chromium_bypass_list"],
    "how the DevTools protocol spells a proxy",
  ),
  entry(
    "ferridriver/src/browser_type.rs",
    &[
      "chromium",
      "chromium_with",
      "firefox",
      "safari",
      "ladybird",
      "lightpanda",
      "blood_browser",
      "CHROMIUM",
      "FIREFOX",
      "WEBKIT",
      "SAFARI",
      "LADYBIRD",
      "LIGHTPANDA",
      "BLOOD_BROWSER",
    ],
    "the entry points that users call, one for each browser",
  ),
  entry(
    "ferridriver/src/lib.rs",
    &[
      "chromium",
      "firefox",
      "safari",
      "ladybird",
      "lightpanda",
      "blood_browser",
    ],
    "the same entry points, exported",
  ),
  entry(
    "ferridriver-node/src/browser_type.rs",
    &[
      "chromium",
      "chromium_with",
      "firefox",
      "safari",
      "ladybird",
      "lightpanda",
      "blood_browser",
    ],
    "the same entry points in JavaScript",
  ),
  entry(
    "ferridriver-node/src/install.rs",
    &[
      "chromium",
      "chromium-headless-shell",
      "firefox",
      "moz-firefox",
      "CHROMIUM",
      "FIREFOX",
      "MOZ_FIREFOX",
      "install_chromium",
      "install_chromium_with_deps",
      "install_chromium_headless_shell",
      "install_firefox",
      "install_moz_firefox",
      "find_installed_chromium",
      "find_installed_firefox",
      "find_installed_moz_firefox",
    ],
    "exported functions that each install or find one browser",
  ),
  entry(
    "ferridriver-node/src/lib.rs",
    &[
      "chromium",
      "firefox",
      "safari",
      "ladybird",
      "lightpanda",
      "blood_browser",
      "install_chromium",
      "install_chromium_with_deps",
      "install_chromium_headless_shell",
      "install_firefox",
      "install_moz_firefox",
      "find_installed_chromium",
      "find_installed_firefox",
      "find_installed_moz_firefox",
    ],
    "the same functions, exported",
  ),
  entry(
    "ferridriver/src/android.rs",
    &["CHROMIUM_SWITCHES", "chromium_command_line"],
    "the command line of Chromium on a phone, which has no other browser to drive",
  ),
  entry(
    "ferridriver/src/device.rs",
    &["SAFARI", "SAFARI_ON_A_DEVICE"],
    "an iOS simulator has no other browser",
  ),
  entry(
    "ferridriver/src/ios.rs",
    &["safari"],
    "an iOS simulator has no other browser",
  ),
  entry(
    "ferridriver/src/state/discover.rs",
    &["CHROMIUM_SWITCHES"],
    "the switches that every Chromium starts with",
  ),
  entry(
    "ferridriver/src/state/mod.rs",
    &["CHROMIUM_SWITCHES"],
    "the same switches, for a Chromium on a phone",
  ),
  entry(
    "ferridriver/src/options/mod.rs",
    &["append_chromium_spki_flag"],
    "a switch of Chromium",
  ),
  entry(
    "ferridriver/src/options/tls.rs",
    &["append_chromium_spki_flag"],
    "a switch of Chromium",
  ),
  entry(
    "ferridriver-cli/src/commands/fetch/mod.rs",
    &["append_chromium_spki_flag"],
    "a switch of Chromium",
  ),
  entry(
    "ferridriver/src/options/context.rs",
    &["chromium_server", "chromium_bypass_list"],
    "how the DevTools protocol spells a proxy",
  ),
  entry(
    "ferridriver/src/backend/firefox_profile.rs",
    &["allow_firefox_start"],
    "the profile that a Firefox starts with",
  ),
  entry(
    "ferridriver/src/backend/mod.rs",
    &["firefox_profile"],
    "the profile that a Firefox starts with",
  ),
  entry(
    "ferridriver/src/backend/types.rs",
    &["firefox"],
    "a feature of the crate",
  ),
  entry(
    "ferridriver/src/backend/juggler/",
    &["FIREFOX", "firefox_profile", "allow_firefox_start"],
    "only Playwright's Firefox speaks this protocol",
  ),
  entry(
    "ferridriver/src/backend/webkit/",
    &["WEBKIT", "SAFARI_SURFACE_SHIM"],
    "only Playwright's WebKit speaks this protocol",
  ),
  entry(
    "ferridriver/src/selectors/mod.rs",
    &["chromium", "firefox"],
    "the names of engines that an injected script asks for",
  ),
  entry(
    "ferridriver-annotate/src/resolver/stack.rs",
    &["parse_safari_stack_line"],
    "a format of stack traces",
  ),
  entry(
    "ferridriver-bidi-proto/src/capabilities.rs",
    &["safari_web_socket_url"],
    "a capability that the protocol calls so",
  ),
  entry(
    "ferridriver-cdp-proto/src/tracing.rs",
    &["chrome"],
    "a format of traces",
  ),
  entry(
    "ferridriver-juggler-proto/",
    &["FIREFOX_BUILD"],
    "the build that the protocol is that of",
  ),
  entry(
    "ferridriver-cli/src/commands/install.rs",
    &["chromium"],
    "ChromeDriver belongs to a Chromium",
  ),
  entry(
    "ferridriver-install/src/lib.rs",
    &["CHROMIUM", "chromium", "installed_chromium_version", "of_chromium"],
    "ChromeDriver is that of the installed Chromium",
  ),
  entry(
    "ferridriver-install/src/linux.rs",
    &["chromium"],
    "the packages that a family of engines needs",
  ),
  entry(
    "ferridriver-session/src/picker.rs",
    &["chrome"],
    "the frame around a page, and no browser",
  ),
  entry(
    "ferridriver-session/src/protocol.rs",
    &["chrome"],
    "the frame around a page, and no browser",
  ),
  entry("ferridriver-test/src/logging.rs", &["chrome"], "a format of traces"),
  entry(
    "ferridriver-test/src/api_steps.rs",
    &["chrome"],
    "a scheme of addresses",
  ),
  entry(
    "ferridriver-types/",
    &["Chromium", "Firefox", "chromium", "firefox"],
    "the engine that Playwright's list names for a device",
  ),
  entry(
    "ferridriver-gate/",
    &["chromium", "firefox"],
    "the projects of our own end-to-end suite",
  ),
  entry(
    "ferridriver-fixtures/",
    &["chromium", "Chromium", "Firefox", "CHROMIUM", "FIREFOX", "WEBKIT"],
    "programs that only tests run",
  ),
  entry("ferridriver-test/src/bin/", &["chromium"], "benchmarks of one browser"),
  entry(
    "ferridriver-viewer/src/lib.rs",
    &["chromium"],
    "a window without tabs, which only Chromium opens",
  ),
  entry(
    "ferridriver-codegen/src/recorder/headed.rs",
    &["chromium"],
    "the recorder draws over a window of Chromium",
  ),
];

/// Where a browser is started, told apart or treated in its own way by code that serves every
/// browser. A description that says how its browser is started takes each of these away.
const LAUNCHERS: &[Entry] = &[
  entry(
    "ferridriver/src/options/launch.rs",
    &[
      "CHROMIUM",
      "FIREFOX",
      "WEBKIT",
      "SAFARI",
      "LADYBIRD",
      "LIGHTPANDA",
      "BLOOD_BROWSER",
    ],
    "which backends drive which browser",
  ),
  entry(
    "ferridriver/src/state/launch.rs",
    &[
      "SAFARI",
      "LADYBIRD",
      "LIGHTPANDA",
      "append_chromium_spki_flag",
      "launch_chromium",
      "launch_playwright_firefox",
      "launch_stock_firefox",
      "launch_safari",
      "launch_ladybird",
      "launch_lightpanda",
      "lightpanda",
    ],
    "one launcher for each browser",
  ),
  entry(
    "ferridriver/src/state/webdriver.rs",
    &[
      "safari",
      "firefox",
      "launch_stock_firefox",
      "launch_safari",
      "launch_ladybird",
      "ladybird_webdriver",
    ],
    "starting what speaks WebDriver, and the name that a service is asked for",
  ),
  entry(
    "ferridriver/src/backend/bidi/browser.rs",
    &["ladybird", "launch_ladybird", "is_chromium"],
    "starting Ladybird, and whose windows have a size",
  ),
  entry(
    "ferridriver/src/backend/bidi/session.rs",
    &[
      "firefox",
      "launch_firefox",
      "firefox_path",
      "firefox_profile",
      "firefox_default_prefs",
      "allow_firefox_start",
      "FIREFOX_PREFS",
      "write_firefox_download_prefs",
    ],
    "starting Firefox",
  ),
  entry(
    "ferridriver/src/backend/cdp/",
    &[
      "chromium_path",
      "launch_lightpanda",
      "lightpanda",
      "LIGHTPANDA",
      "HeadlessChrome",
    ],
    "starting over the DevTools protocol",
  ),
  entry(
    "ferridriver/src/backend/webdriver/",
    &[
      "safari",
      "chrome",
      "ladybird",
      "launch_safari",
      "launch_ladybird",
      "ladybird_webdriver",
      "safari_web_socket_url",
      "is_chromium",
      "CHROMIUM",
    ],
    "starting Safari and Ladybird, and what each is asked for",
  ),
  entry(
    "ferridriver/src/web_mcp.rs",
    &["is_chromium", "firefox", "legacy_chromium_input"],
    "which form of a young standard a browser has",
  ),
  entry(
    "ferridriver-config/src/test/mod.rs",
    &["CHROMIUM", "WEBKIT"],
    "which browsers a context made ahead is quicker in",
  ),
];

/// Options that have a browser in the name that users write.
const OPTIONS: &[&str] = &["ChromiumTransport", "chromium_sandbox", "firefox_user_prefs"];

/// Names that are ordinary words, or those of a protocol, and are then no browser's.
const WORDS: &[&str] = &["stable", "beta", "dev", "canary", "webkit"];

struct Names {
  /// What a string must not be.
  strings: BTreeSet<String>,
  /// What an identifier must not have among its words.
  words: BTreeSet<String>,
  constants: BTreeSet<&'static str>,
}

impl Names {
  fn known() -> Self {
    let mut strings = BTreeSet::new();
    let mut words = BTreeSet::new();
    for product in Product::ALL {
      let description = product.description();
      words.insert(product.name().replace('-', "_"));
      strings.extend([product.name().to_owned(), product.title().to_owned()]);
      strings.extend(description.aliases.iter().map(ToString::to_string));
      strings.extend(description.find.env.iter().map(ToString::to_string));
      for channel in &*description.channels {
        strings.extend([channel.name.to_string(), channel.title.to_string()]);
        strings.extend(channel.aliases.iter().map(ToString::to_string));
        strings.extend(channel.find.env.iter().map(ToString::to_string));
      }
      for release in product.releases() {
        strings.extend([release.target.to_string(), release.title.to_string()]);
        if let Source::GitHub { repository } = &release.source {
          strings.insert(repository.to_string());
        }
      }
    }
    for word in WORDS {
      strings.remove(*word);
      words.remove(*word);
    }
    Self {
      strings,
      words,
      constants: [
        "CHROMIUM",
        "FIREFOX",
        "WEBKIT",
        "SAFARI",
        "LADYBIRD",
        "LIGHTPANDA",
        "BLOOD_BROWSER",
      ]
      .into(),
    }
  }

  fn is_in(&self, identifier: &str) -> bool {
    let snake = snake(identifier);
    let padded = format!("_{snake}_");
    self.words.iter().any(|word| padded.contains(&format!("_{word}_")))
  }
}

/// `BloodBrowser`, `BLOOD_BROWSER` and `blood_browser` as the last.
fn snake(identifier: &str) -> String {
  let mut out = String::new();
  let mut was_lower = false;
  for letter in identifier.chars() {
    if letter.is_uppercase() && was_lower {
      out.push('_');
    }
    was_lower = letter.is_lowercase() || letter.is_ascii_digit();
    out.extend(letter.to_lowercase());
  }
  out
}

/// The names in `code`, each with its line. What is only compiled for tests is passed over, and so
/// is what documents.
fn named(code: TokenStream, names: &Names, found: &mut Vec<(usize, String)>) {
  let mut tokens = code.into_iter().peekable();
  let mut is_for_tests = false;
  let mut after_family = false;
  while let Some(token) = tokens.next() {
    match token {
      TokenTree::Punct(punct) if punct.as_char() == '#' => {
        if matches!(tokens.peek(), Some(TokenTree::Punct(bang)) if bang.as_char() == '!') {
          tokens.next();
        }
        if let Some(TokenTree::Group(attribute)) =
          tokens.next_if(|next| matches!(next, TokenTree::Group(group) if group.delimiter() == Delimiter::Bracket))
        {
          let text = attribute.stream().to_string().replace(' ', "");
          is_for_tests |= text == "test" || text == "tokio::test" || is_test_only(&text);
          if !text.starts_with("doc") && !text.starts_with("cfg") {
            named(attribute.stream(), names, found);
          }
        }
      },
      TokenTree::Group(group) => {
        let ends_an_item = group.delimiter() == Delimiter::Brace;
        if !is_for_tests {
          named(group.stream(), names, found);
        }
        if ends_an_item {
          is_for_tests = false;
        }
      },
      TokenTree::Punct(punct) => {
        after_family &= punct.as_char() == ':';
        if punct.as_char() == ';' || (punct.as_char() == ',' && is_for_tests) {
          is_for_tests = false;
        }
      },
      _ if is_for_tests => {},
      TokenTree::Ident(identifier) => {
        let text = identifier.to_string();
        let is_of_a_family = std::mem::take(&mut after_family);
        if text == "Family" {
          after_family = true;
        } else if is_of_a_family || OPTIONS.contains(&&*text) {
          continue;
        }
        if names.constants.contains(&*text) || names.is_in(&text) {
          found.push((identifier.span().start().line, text));
        }
      },
      TokenTree::Literal(literal) => {
        let text = literal.to_string();
        let bare = text.trim_start_matches(['b', 'c', 'r']).trim_matches(['#', '"']);
        if names.strings.contains(bare) {
          found.push((literal.span().start().line, text));
        }
      },
    }
  }
}

/// Whether `cfg(..)` holds in a test build alone.
fn is_test_only(attribute: &str) -> bool {
  attribute == "cfg(test)" || attribute.starts_with("cfg(all(test,")
}

fn sources(dir: &Path, into: &mut Vec<PathBuf>) -> std::io::Result<()> {
  for entry in std::fs::read_dir(dir)? {
    let path = entry?.path();
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    if path.is_dir() {
      if !["tests", "examples", "benches", "node_modules", "target"].contains(&&*name) {
        sources(&path, into)?;
      }
    } else if path.extension().is_some_and(|extension| extension == "rs") && !name.ends_with("tests") {
      into.push(path);
    }
  }
  Ok(())
}

#[test]
fn only_a_description_names_a_browser() {
  let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
  let names = Names::known();
  let mut files = Vec::new();
  sources(crates, &mut files).unwrap();
  files.sort();
  let descriptions = crates.join("ferridriver-product/src");
  files.retain(|file| !file.starts_with(&descriptions));
  let listed: Vec<&Entry> = ALLOWED.iter().chain(LAUNCHERS).collect();
  let mut used: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
  let mut wrong = Vec::new();
  for file in files {
    let path = file.strip_prefix(crates).unwrap().to_string_lossy().replace('\\', "/");
    let code: TokenStream = std::fs::read_to_string(&file).unwrap().parse().unwrap();
    let mut found = Vec::new();
    named(code, &names, &mut found);
    for (line, name) in found {
      let entry = listed.iter().find(|entry| {
        let is_here = entry.path == path || (entry.path.ends_with('/') && path.starts_with(entry.path));
        is_here && entry.names.contains(&name.trim_matches('"'))
      });
      let known = entry.and_then(|entry| {
        let name = entry.names.iter().find(|listed| **listed == name.trim_matches('"'))?;
        Some((entry.path, *name))
      });
      match known {
        Some((path, name)) => {
          used.entry(path).or_default().insert(name);
        },
        None => wrong.push(format!("{path}:{line}: {name}")),
      }
    }
  }
  assert!(
    wrong.is_empty(),
    "only the description of a browser names it (ferridriver-product/src/products); ask it instead:\n{}",
    wrong.join("\n")
  );
  for Entry { path, names, why } in listed {
    let used = used.get(path);
    let gone: Vec<_> = names
      .iter()
      .filter(|name| !used.is_some_and(|used| used.contains(*name)))
      .collect();
    assert!(
      gone.is_empty(),
      "{path} no longer has {gone:?} ({why}): take them off the list"
    );
  }
}

#[test]
fn a_name_is_found_wherever_code_has_it() {
  let names = Names::known();
  let found = |code: &str| {
    let mut found = Vec::new();
    named(code.parse().unwrap(), &names, &mut found);
    found.into_iter().map(|(_, name)| name).collect::<Vec<_>>()
  };
  assert_eq!(found("if name == \"firefox\" {}"), ["\"firefox\""]);
  assert_eq!(found("fn launch_ladybird() {}"), ["launch_ladybird"]);
  assert_eq!(found("enum Kind { BloodBrowser }"), ["BloodBrowser"]);
  assert_eq!(found("products::CHROMIUM"), ["CHROMIUM"]);
  assert_eq!(found("env::var(\"LIGHTPANDA_PATH\")"), ["\"LIGHTPANDA_PATH\""]);
  assert_eq!(
    found("#[arg(default_value = \"chromium\")] browser: String"),
    ["\"chromium\""]
  );
  assert_eq!(found("Family::Chromium == products::WEBKIT"), ["WEBKIT"]);
  let none: [&str; 0] = [];
  assert_eq!(found("options.chromium_sandbox"), none);
  assert_eq!(found("/// firefox\nfn launch() {}"), none);
  assert_eq!(found("#[cfg(test)] mod tests { const A: &str = \"firefox\"; }"), none);
  assert_eq!(found("#[cfg(feature = \"firefox\")] fn launch() {}"), none);
  assert_eq!(found("Protocol::WebKit.name() == \"webkit\""), none);
  assert_eq!(
    found("#[cfg(test)] use a::b; const A: &str = \"firefox\";"),
    ["\"firefox\""]
  );
}

#[test]
fn every_constant_is_looked_for() {
  let constants = Names::known().constants;
  assert_eq!(constants.len(), Product::ALL.len());
  for product in Product::ALL {
    let constant = product.name().replace('-', "_").to_uppercase();
    assert!(constants.contains(&*constant), "{constant}");
  }
}
