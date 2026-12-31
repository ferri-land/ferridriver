//! Keys that a config of an older release has under another name.
//!
//! An unknown key is a warning, as it may be a newer release's. One of these was read once, so the
//! run would go on without what it asks for: a proxy, the browser, the tests to run. It is refused.

use std::fmt::Write as _;

use serde_json::Value;

/// What became of a key.
#[derive(Clone, Copy)]
enum Now {
  /// It has another name; each `*` is what the old one had there.
  At(&'static str),
  /// The same, with something else to know.
  Noted(&'static str, &'static str),
}

use Now::{At, Noted};

const IN_MS: &str = "in milliseconds";

/// The first that fits a key speaks for it and for all that is below it. `*` stands for any one name.
const RETIRED: &[(&str, Now)] = &[
  ("scriptRoot", At("scripting.root")),
  ("artifactsRoot", At("artifacts.dir")),
  ("artifactsMaxBytes", At("artifacts.maxBytes")),
  ("engine.timeoutMs", At("scripting.limits.timeout")),
  ("engine.maxMemoryBytes", At("scripting.limits.maxMemoryBytes")),
  ("engine.maxConsoleBytes", At("scripting.limits.maxConsoleBytes")),
  (
    "engine.maxConsoleEntryBytes",
    At("scripting.limits.maxConsoleEntryBytes"),
  ),
  ("engine.maxSessionVms", At("scripting.limits.maxSessions")),
  (
    "engine.sessionIdleTtlSecs",
    Noted("scripting.limits.sessionIdleTimeout", IN_MS),
  ),
  (
    "scripting.allow.commands.*.timeoutMs",
    At("scripting.allow.commands.*.timeout"),
  ),
  ("webBotAuth.validitySecs", Noted("webBotAuth.validity", IN_MS)),
  // The browsers of the MCP server are those of every command.
  ("mcp.browser.chromeArgs", At("browser.args")),
  ("mcp.browser.chrome_args", At("browser.args")),
  ("mcp.browser.protocol", At("browser.backend")),
  ("mcp.browser.executable_path", At("browser.executablePath")),
  ("mcp.browser.user_data_dir", At("browser.userDataDir")),
  ("mcp.browser.ignore_default_args", At("browser.ignoreDefaultArgs")),
  ("mcp.browser.instance_args_command", At("browser.instanceArgsCommand")),
  (
    "mcp.browser.instance_discover_command",
    At("browser.instanceDiscoverCommand"),
  ),
  ("mcp.browser.default_instance", At("browser.defaultInstance")),
  ("mcp.browser.commandCacheTtl", Noted("browser.commandCacheTtl", IN_MS)),
  ("mcp.browser.command_cache_ttl", Noted("browser.commandCacheTtl", IN_MS)),
  ("mcp.browser.*", At("browser.*")),
  ("mcp.server.settleTimeoutMs", At("mcp.server.settleTimeout")),
  ("mcp.server.settle_timeout_ms", At("mcp.server.settleTimeout")),
  ("mcp.server.extra_instructions", At("mcp.server.extraInstructions")),
  ("mcp.remote_artifacts", At("mcp.remoteArtifacts")),
  ("mcp.frame_untrusted", At("mcp.frameUntrusted")),
  ("mcp.confirm_consequential", At("mcp.confirmConsequential")),
  ("browser.protocol", At("browser.backend")),
  ("browser.policy.allow_navigate", At("browser.policy.allowNavigate")),
  ("browser.policy.deny_navigate", At("browser.policy.denyNavigate")),
  (
    "browser.policy.block_private_networks",
    At("browser.policy.blockPrivateNetworks"),
  ),
  ("browser.policy.allow_schemes", At("browser.policy.allowSchemes")),
  (
    "browser.instanceArgsCommand.timeoutMs",
    At("browser.instanceArgsCommand.timeout"),
  ),
  (
    "browser.instanceDiscoverCommand.timeoutMs",
    At("browser.instanceDiscoverCommand.timeout"),
  ),
  // The browser of the tests.
  ("test.browser.browser", At("test.use.browserName")),
  ("test.browser.protocol", At("test.use.backend")),
  ("test.browser.use", At("test.use")),
  (
    "test.browser.executablePath",
    At("test.use.launchOptions.executablePath"),
  ),
  ("test.browser.args", At("test.use.launchOptions.args")),
  ("test.browser.slowMo", At("test.use.launchOptions.slowMo")),
  (
    "test.browser.firefoxUserPrefs",
    At("test.use.launchOptions.firefoxUserPrefs"),
  ),
  ("test.browser.instances", At("browser.instances")),
  ("test.browser.defaultInstance", At("browser.defaultInstance")),
  ("test.browser.default_instance", At("browser.defaultInstance")),
  ("test.browser.instanceArgsCommand", At("browser.instanceArgsCommand")),
  ("test.browser.instance_args_command", At("browser.instanceArgsCommand")),
  (
    "test.browser.instanceDiscoverCommand",
    At("browser.instanceDiscoverCommand"),
  ),
  (
    "test.browser.instance_discover_command",
    At("browser.instanceDiscoverCommand"),
  ),
  ("test.browser.commandCacheTtl", Noted("browser.commandCacheTtl", IN_MS)),
  (
    "test.browser.command_cache_ttl",
    Noted("browser.commandCacheTtl", IN_MS),
  ),
  ("test.browser.*", At("test.use.*")),
  ("test.baseUrl", At("test.use.baseURL")),
  ("test.baseURL", At("test.use.baseURL")),
  ("test.storageState", At("test.use.storageState")),
  ("test.screenshot", At("test.use.screenshot")),
  (
    "test.screenshotOnFailure",
    Noted("test.use.screenshot", "`only-on-failure` or `off`"),
  ),
  ("test.video", At("test.use.video")),
  ("test.trace", At("test.use.trace")),
  ("test.expectTimeout", At("test.expect.timeout")),
  ("test.configGrep", At("test.grep")),
  ("test.configGrepInvert", At("test.grepInvert")),
  ("test.failFast", Noted("test.maxFailures", "1 stops at the first")),
  (
    "test.webServer.*.ignoreHttpsErrors",
    At("test.webServer.*.ignoreHTTPSErrors"),
  ),
  (
    "test.webServer.ignoreHttpsErrors",
    At("test.webServer.ignoreHTTPSErrors"),
  ),
  // Feature files are test files, and how they run is a table of its own.
  ("test.features", At("test.testMatch")),
  ("test.steps", At("test.bdd.steps")),
  ("test.tags", At("test.bdd.tags")),
  ("test.dryRun", At("test.bdd.dryRun")),
  ("test.strict", At("test.bdd.strict")),
  ("test.examplesTitleFormat", At("test.bdd.examplesTitleFormat")),
  ("test.builtinSteps", At("test.bdd.builtinSteps")),
  ("test.isolate", At("test.bdd.isolate")),
  ("test.order", At("test.bdd.order")),
  ("test.language", At("test.bdd.language")),
  ("test.worldParameters", At("test.bdd.worldParameters")),
  ("test.projects.*.features", At("test.projects.*.testMatch")),
  ("test.projects.*.steps", At("test.projects.*.bdd.steps")),
  ("test.projects.*.tags", At("test.projects.*.bdd.tags")),
  // `use` takes any key, as fixtures read it, so nothing else would say that these do nothing.
  ("test.use.baseUrl", At("test.use.baseURL")),
  ("test.use.bypassCsp", At("test.use.bypassCSP")),
  ("test.use.extraHttpHeaders", At("test.use.extraHTTPHeaders")),
  ("test.use.ignoreHttpsErrors", At("test.use.ignoreHTTPSErrors")),
];

/// What `[browser.instances.<name>]` and `[browser.defaultInstance]` call otherwise.
const RETIRED_OF_INSTANCE: &[(&str, &str)] = &[
  ("chromeArgs", "args"),
  ("chrome_args", "args"),
  ("args_command", "argsCommand"),
  ("argsCommand.timeoutMs", "argsCommand.timeout"),
  ("discover_command", "discoverCommand"),
  ("discoverCommand.timeoutMs", "discoverCommand.timeout"),
  ("connect_url", "connectUrl"),
  ("discover_profile", "discoverProfile"),
  ("user_data_dir", "userDataDir"),
  ("executable_path", "executablePath"),
  ("protocol", "backend"),
  ("ignore_default_args", "ignoreDefaultArgs"),
];

/// Variables with a name of their own, which are the keys' own now.
const RETIRED_ENV: &[(&str, &str)] = &[
  ("FERRIDRIVER_ARTIFACTS_ROOT", "artifacts.dir"),
  ("FERRIDRIVER_BACKEND", "test.use.backend"),
  ("FERRIDRIVER_FEATURES", "test.testMatch"),
  ("FERRIDRIVER_GLOBAL_TIMEOUT", "test.globalTimeout"),
  ("FERRIDRIVER_RETRIES", "test.retries"),
  ("FERRIDRIVER_SCRIPT_ROOT", "scripting.root"),
  ("FERRIDRIVER_TAGS", "test.bdd.tags"),
  ("FERRIDRIVER_TIMEOUT", "test.timeout"),
  ("FERRIDRIVER_TRACE", "test.use.trace"),
  ("FERRIDRIVER_VIDEO", "test.use.video"),
  ("FERRIDRIVER_WORKERS", "test.workers"),
];

/// Refuse a document of `source` that sets any of them, naming them all.
pub(super) fn refuse_retired(document: &Value, source: &str) -> anyhow::Result<()> {
  let found = retired_keys(document);
  if found.is_empty() {
    return Ok(());
  }
  let mut message = format!("{source}: these settings have moved, and would not apply:");
  for (old, new, note) in &found {
    let _ = write!(message, "\n  `{old}` is now `{new}`");
    if let Some(note) = note {
      let _ = write!(message, " ({note})");
    }
  }
  anyhow::bail!(message)
}

/// The same for one variable, which sets the key `overlay` holds.
pub(super) fn refuse_retired_env(name: &str, overlay: &Value) -> anyhow::Result<()> {
  let Some((old, new, note)) = retired_keys(overlay).into_iter().next() else {
    return Ok(());
  };
  let note = note.map_or_default(|note| format!(", {note}"));
  anyhow::bail!(
    "${name}: `{old}` is now `{new}`{note}, so set ${} instead",
    variable_of(&new)
  )
}

/// Refuse a variable that has no section in its name and set a key once.
pub(super) fn refuse_retired_variable(name: &str) -> anyhow::Result<()> {
  match RETIRED_ENV.iter().find(|(old, _)| *old == name) {
    Some((_, key)) => anyhow::bail!("${name} is now ${}, for `{key}`", variable_of(key)),
    None => Ok(()),
  }
}

/// `test.use.baseURL` as the environment spells it: `FERRIDRIVER_TEST__USE__BASE_URL`.
fn variable_of(key: &str) -> String {
  let mut name = String::from("FERRIDRIVER_");
  let mut last = '_';
  let mut letters = key.chars().peekable();
  while let Some(letter) = letters.next() {
    if letter == '.' {
      name.push_str("__");
      last = '_';
      continue;
    }
    let ends_an_acronym = last.is_ascii_uppercase() && letters.peek().is_some_and(char::is_ascii_lowercase);
    if letter.is_ascii_uppercase() && (last.is_ascii_lowercase() || ends_an_acronym) {
      name.push('_');
    }
    name.push(letter.to_ascii_uppercase());
    last = letter;
  }
  name
}

type Found = (String, String, Option<&'static str>);

fn retired_keys(document: &Value) -> Vec<Found> {
  let mut found = Vec::new();
  find_extensions(document, &mut found);
  find(document, &mut Vec::new(), &mut found);
  // A profile is a `[test]` table by another name.
  let profiles = document.pointer("/test/profiles").and_then(Value::as_object);
  for (name, profile) in profiles.into_iter().flatten() {
    let at = format!("test.profiles.{name}");
    let mut inside = Vec::new();
    find(profile, &mut vec!["test".to_owned()], &mut inside);
    found.extend(inside.into_iter().map(|(old, new, note)| {
      let within = |key: &str| key.strip_prefix("test.").map(|rest| format!("{at}.{rest}"));
      (within(&old).unwrap_or(old), within(&new).unwrap_or(new), note)
    }));
  }
  found
}

/// `extensions` was a list of paths, or a table of settings for them all.
fn find_extensions(document: &Value, found: &mut Vec<Found>) {
  let Some(extensions) = document.get("extensions") else {
    return;
  };
  let mut add = |old: &str, new: &str, note| found.push((old.to_owned(), new.to_owned(), Some(note)));
  if extensions.is_array() {
    add(
      "extensions",
      "extensions.<name>",
      "the path of each under a name you give it",
    );
    return;
  }
  // Any name can be an extension's, so what these hold tells.
  let is_table_of_old = |key: &str| {
    extensions
      .get(key)
      .is_some_and(|value| value.is_object() && value.get("path").is_none())
  };
  if extensions.get("paths").is_some_and(Value::is_array) {
    add(
      "extensions.paths",
      "extensions.<name>.path",
      "each under a name you give it",
    );
  }
  if is_table_of_old("settings") {
    add(
      "extensions.settings",
      "extensions.<name>.settings",
      "each beside its path",
    );
  }
  if is_table_of_old("policy") {
    add(
      "extensions.policy",
      "extensions.<name>.allow",
      "what each may do, beside its path",
    );
  }
}

/// `at` is where `value` stands.
fn find(value: &Value, at: &mut Vec<String>, found: &mut Vec<Found>) {
  match value {
    Value::Object(map) => {
      for (key, child) in map {
        at.push(key.clone());
        let names: Vec<&str> = at.iter().map(String::as_str).collect();
        match retired(&names) {
          Some((new, note)) => found.push((names.join("."), new, note)),
          None => find(child, at, found),
        }
        at.pop();
      }
    },
    // Projects and servers go by their number.
    Value::Array(items) => {
      for (index, child) in items.iter().enumerate() {
        at.push(index.to_string());
        find(child, at, found);
        at.pop();
      }
    },
    _ => {},
  }
}

fn retired(key: &[&str]) -> Option<(String, Option<&'static str>)> {
  if let Some(new) = retired_of_instance(key) {
    return Some((new, None));
  }
  // A project has the `browser` and the `use` that the whole table has.
  if let ["test", "projects", index, "browser" | "use", ..] = key {
    let of_all: Vec<&str> = std::iter::once("test").chain(key[3..].iter().copied()).collect();
    let (new, note) = retired(&of_all)?;
    let new = match new.strip_prefix("test.") {
      Some(rest) => format!("test.projects.{index}.{rest}"),
      None => new,
    };
    return Some((new, note));
  }
  RETIRED.iter().find_map(|(old, now)| {
    let names = fits(old, key)?;
    let (new, note) = match *now {
      At(new) => (new, None),
      Noted(new, note) => (new, Some(note)),
    };
    let mut names = names.into_iter();
    let new: Vec<&str> = new
      .split('.')
      .map(|part| {
        if part == "*" {
          names.next().unwrap_or(part)
        } else {
          part
        }
      })
      .collect();
    Some((new.join("."), note))
  })
}

fn retired_of_instance(key: &[&str]) -> Option<String> {
  let (at, rest) = match key {
    ["browser", "defaultInstance", rest @ ..] => ("browser.defaultInstance".to_owned(), rest),
    ["browser", "instances", name, rest @ ..] => (format!("browser.instances.{name}"), rest),
    _ => return None,
  };
  let rest = rest.join(".");
  RETIRED_OF_INSTANCE
    .iter()
    .find(|(old, _)| *old == rest)
    .map(|(_, new)| format!("{at}.{new}"))
}

/// What the `*` of `pattern` stand for in `key`, if it fits.
fn fits<'a>(pattern: &str, key: &[&'a str]) -> Option<Vec<&'a str>> {
  let parts: Vec<&str> = pattern.split('.').collect();
  if parts.len() != key.len() {
    return None;
  }
  let mut names = Vec::new();
  for (part, name) in parts.into_iter().zip(key) {
    match part {
      "*" => names.push(*name),
      part if part == *name => {},
      _ => return None,
    }
  }
  Some(names)
}
