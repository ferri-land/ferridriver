use std::path::{Path, PathBuf};

use serde_json::Value;

use super::merge::{append_unique, camel_case_segment, nest, parse_env_value};
use super::paths::{anchored, normalize, normalize_path};
use super::{parse_file, suggestion_for};

#[test]
fn camel_case_segment_joins_words() {
  assert_eq!(camel_case_segment("BROWSER"), "browser");
  assert_eq!(camel_case_segment("INSTANCE_ARGS_COMMAND"), "instanceArgsCommand");
  assert_eq!(camel_case_segment("MCP"), "mcp");
  assert_eq!(camel_case_segment("BASE_URL"), "baseURL");
  assert_eq!(camel_case_segment("EXTRA_HTTP_HEADERS"), "extraHTTPHeaders");
  assert_eq!(camel_case_segment("CONNECT_URL"), "connectUrl");
}

#[test]
fn nest_builds_nested_objects() {
  let v = nest("a.b.c", Value::Bool(true));
  assert_eq!(v["a"]["b"]["c"], Value::Bool(true));
}

#[test]
fn parse_env_value_prefers_json() {
  assert_eq!(parse_env_value("true"), Value::Bool(true));
  assert_eq!(parse_env_value("7"), Value::from(7));
  assert_eq!(parse_env_value(r#"["--a"]"#), Value::from(vec!["--a"]));
  assert_eq!(parse_env_value("cdp-ws"), Value::String("cdp-ws".into()));
}

#[test]
fn normalize_path_removes_dot_segments() {
  assert_eq!(normalize_path(Path::new("/a/./b/../c")), PathBuf::from("/a/c"));
}

#[test]
fn normalize_path_cannot_climb_past_the_root() {
  // A source map's `../`-heavy entry joined onto a shallow cwd
  // produces more `..` than there are components. The OS reads `/..`
  // as `/`; keeping the `..` made the result compare as a prefix of
  // nothing, which is how a multi-project run came to report "no
  // tests matched" for a testDir outside the working directory.
  assert_eq!(
    normalize_path(Path::new("/one/two/../../../../tmp/specs/a.ts")),
    PathBuf::from("/tmp/specs/a.ts")
  );
  // A relative path still keeps the `..` it needs.
  assert_eq!(normalize_path(Path::new("a/../../b")), PathBuf::from("../b"));
}

#[test]
fn anchored_leaves_absolute_tilde_and_templates_alone() {
  let dir = Path::new("/base");
  let expected = normalize_path(&dir.join("x.ts")).to_string_lossy().into_owned();
  assert_eq!(anchored(dir, "./x.ts").as_deref(), Some(expected.as_str()));
  assert_eq!(anchored(dir, "x.ts").as_deref(), Some(expected.as_str()));
  assert!(anchored(dir, "/abs/x.ts").is_none());
  assert!(anchored(dir, "~/x.ts").is_none());
  assert!(anchored(dir, "/tmp/${INSTANCE}/profile").is_none());
  assert!(anchored(dir, "profiles/${INSTANCE}").is_none());
}

#[test]
fn append_unique_concatenates_without_duplicates() {
  let mut base = Value::from(vec!["--a", "--b"]);
  append_unique(&mut base, &Value::from(vec!["--b", "--c"]));
  assert_eq!(base, Value::from(vec!["--a", "--b", "--c"]));
}

#[test]
fn normalize_makes_a_table_of_an_extension_that_is_a_path() {
  let mut v = serde_json::json!({ "extensions": { "acme": "./a.ts" } });
  normalize(&mut v);
  assert_eq!(v, serde_json::json!({ "extensions": { "acme": { "path": "./a.ts" } } }));
}

#[test]
fn suggestion_names_the_camel_case_spelling() {
  assert!(suggestion_for("browser.user_data_dir").contains("userDataDir"));
  assert_eq!(suggestion_for("browser.nonsense"), "");
}

#[test]
fn yaml_keeps_on_and_yes_as_strings() {
  let dir = tempfile::tempdir().unwrap();
  let path = dir.path().join("ferridriver.yaml");
  std::fs::write(
    &path,
    "test:\n  use:\n    trace: { mode: on, snapshots: false }\n    video: on\n    note: yes\n    headless: true\n",
  )
  .unwrap();
  let value = parse_file(&path).unwrap();
  let used = &value["test"]["use"];
  assert_eq!(used["trace"]["mode"], "on");
  assert_eq!(used["trace"]["snapshots"], false);
  assert_eq!(used["video"], "on");
  assert_eq!(used["note"], "yes");
  assert_eq!(used["headless"], true);
}

#[test]
fn tests_run_on_the_browser_that_every_host_opens() {
  let used = |toml: &str| {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ferridriver.toml");
    std::fs::write(&path, toml).unwrap();
    let mut options = super::LoadOptions::isolated(dir.path());
    options.explicit = Some(path);
    let resolved = super::resolve(&options).unwrap();
    assert!(resolved.warnings.is_empty(), "{:?}", resolved.warnings);
    let mut test = *resolved.config.test;
    test.apply_use_options();
    (test.browser, resolved.config.mcp)
  };
  let (test, mcp) = used("[browser]\nbrowser = \"firefox\"\nbackend = \"bidi\"\ndevice = \"iPhone 15\"\n");
  assert_eq!((test.browser.as_str(), test.backend.as_str()), ("firefox", "bidi"));
  assert_eq!(test.use_options.is_mobile, Some(true));
  assert_eq!(mcp.browser_selection().unwrap().browser.name(), "firefox");

  let (test, mcp) =
    used("[browser]\nbrowser = \"firefox\"\nbackend = \"bidi\"\n[test.use]\nbrowserName = \"webkit\"\n");
  assert_eq!((test.browser.as_str(), test.backend.as_str()), ("webkit", "webkit"));
  assert_eq!(mcp.browser_selection().unwrap().browser.name(), "firefox");
}

#[test]
fn step_files_are_named_from_the_config_that_names_them() {
  let dir = tempfile::tempdir().unwrap();
  let path = dir.path().join("ferridriver.toml");
  std::fs::write(&path, "[test]\nbdd.steps = [\"steps/*.ts\"]\n").unwrap();
  let mut options = super::LoadOptions::isolated(dir.path().join("elsewhere"));
  options.explicit = Some(path);
  let config = super::resolve(&options).unwrap().config;
  let expected = normalize_path(&dir.path().join("steps/*.ts"))
    .to_string_lossy()
    .into_owned();
  assert_eq!(config.test.bdd.steps, [expected]);
}

fn refusal(toml: &str) -> Option<String> {
  let dir = tempfile::tempdir().unwrap();
  let path = dir.path().join("ferridriver.toml");
  std::fs::write(&path, toml).unwrap();
  let mut options = super::LoadOptions::isolated(dir.path());
  options.explicit = Some(path);
  super::resolve(&options).err().map(|error| error.to_string())
}

#[test]
fn a_key_that_moved_is_refused_with_where_it_went() {
  for (toml, old, new) in [
    (
      "mcp.browser.proxy.server = \"http://p:1\"",
      "mcp.browser.proxy",
      "browser.proxy",
    ),
    ("mcp.browser.chromeArgs = []", "mcp.browser.chromeArgs", "browser.args"),
    (
      "mcp.browser.user_data_dir = \"x\"",
      "mcp.browser.user_data_dir",
      "browser.userDataDir",
    ),
    (
      "mcp.server.settleTimeoutMs = 5",
      "mcp.server.settleTimeoutMs",
      "mcp.server.settleTimeout",
    ),
    (
      "engine.maxSessionVms = 5",
      "engine.maxSessionVms",
      "scripting.limits.maxSessions",
    ),
    ("scriptRoot = \"x\"", "scriptRoot", "scripting.root"),
    ("browser.protocol = \"bidi\"", "browser.protocol", "browser.backend"),
    (
      "browser.instances.acme.connect_url = \"ws://x\"",
      "browser.instances.acme.connect_url",
      "browser.instances.acme.connectUrl",
    ),
    (
      "scripting.allow.commands.git = { run = [\"git\"], timeoutMs = 5 }",
      "scripting.allow.commands.git.timeoutMs",
      "scripting.allow.commands.git.timeout",
    ),
    (
      "test.browser.browser = \"firefox\"",
      "test.browser.browser",
      "test.use.browserName",
    ),
    (
      "test.browser.args = []",
      "test.browser.args",
      "test.use.launchOptions.args",
    ),
    ("test.browser.use.locale = \"fr\"", "test.browser.use", "test.use"),
    (
      "test.browser.instances.a.args = []",
      "test.browser.instances",
      "browser.instances",
    ),
    (
      "test.browser.headless = false",
      "test.browser.headless",
      "test.use.headless",
    ),
    ("test.features = \"*.feature\"", "test.features", "test.testMatch"),
    ("test.strict = false", "test.strict", "test.bdd.strict"),
    (
      "test.use.extraHttpHeaders = { a = \"b\" }",
      "test.use.extraHttpHeaders",
      "test.use.extraHTTPHeaders",
    ),
    (
      "[[test.projects]]\nname = \"a\"\nbrowser.use.proxy.server = \"http://p:1\"",
      "test.projects.0.browser.use",
      "test.projects.0.use",
    ),
    (
      "[[test.projects]]\nname = \"a\"\ntags = \"@a\"",
      "test.projects.0.tags",
      "test.projects.0.bdd.tags",
    ),
    (
      "test.webServer = [{ command = \"x\", ignoreHttpsErrors = true }]",
      "test.webServer.0.ignoreHttpsErrors",
      "test.webServer.0.ignoreHTTPSErrors",
    ),
    (
      "test.profiles.ci.features = \"x\"",
      "test.profiles.ci.features",
      "test.profiles.ci.testMatch",
    ),
    ("extensions = [\"./a.ts\"]", "extensions", "extensions.<name>"),
    (
      "extensions.paths = [\"./a.ts\"]",
      "extensions.paths",
      "extensions.<name>.path",
    ),
    (
      "extensions.policy.net = []",
      "extensions.policy",
      "extensions.<name>.allow",
    ),
  ] {
    let refused = refusal(toml).unwrap_or_else(|| panic!("{toml} loads"));
    assert!(
      refused.contains(&format!("`{old}` is now `{new}`")),
      "{toml}: {refused}"
    );
  }
}

#[test]
fn every_moved_key_of_a_file_is_named_at_once() {
  let refused = refusal("mcp.browser.proxy.server = \"http://p:1\"\ntest.trace = \"on\"\n").unwrap();
  assert!(refused.contains("ferridriver.toml"), "{refused}");
  assert!(refused.contains("`browser.proxy`"), "{refused}");
  assert!(refused.contains("`test.use.trace`"), "{refused}");
}

#[test]
fn an_extension_may_have_a_name_that_was_a_key() {
  assert_eq!(refusal("extensions.policy = \"./policy.ts\""), None);
  assert_eq!(refusal("extensions.settings = { path = \"./settings.ts\" }"), None);
}

#[test]
fn a_variable_that_sets_a_moved_key_is_refused_with_its_new_name() {
  let refused = |name: &str, value: &str| {
    let dir = tempfile::tempdir().unwrap();
    let mut options = super::LoadOptions::isolated(dir.path());
    options.env.insert(name.to_owned(), value.to_owned());
    super::resolve(&options).err().map(|error| error.to_string())
  };
  for (name, instead) in [
    ("FERRIDRIVER_MCP__BROWSER__PROXY", "$FERRIDRIVER_BROWSER__PROXY"),
    ("FERRIDRIVER_TEST__BASE_URL", "$FERRIDRIVER_TEST__USE__BASE_URL"),
    (
      "FERRIDRIVER_TEST__BROWSER__EXECUTABLE_PATH",
      "$FERRIDRIVER_TEST__USE__LAUNCH_OPTIONS__EXECUTABLE_PATH",
    ),
    ("FERRIDRIVER_RETRIES", "$FERRIDRIVER_TEST__RETRIES"),
    ("FERRIDRIVER_BACKEND", "$FERRIDRIVER_TEST__USE__BACKEND"),
  ] {
    let message = refused(name, "7").unwrap_or_else(|| panic!("{name} is taken"));
    assert!(message.contains(name) && message.contains(instead), "{message}");
  }
  assert_eq!(refused("FERRIDRIVER_RETRIES", ""), None);
  assert_eq!(refused("FERRIDRIVER_BROWSER__PROXY__SERVER", "http://p:1"), None);
}

#[test]
fn a_proxy_that_would_be_none_is_refused() {
  for table in ["browser", "browser.instances.a", "test.use"] {
    let misspelled = refusal(&format!("{table}.proxy = {{ url = \"http://p:1\" }}")).unwrap();
    assert!(misspelled.contains("url"), "{misspelled}");
    let nowhere = refusal(&format!("{table}.proxy = {{ bypass = \"localhost\" }}")).unwrap();
    assert!(nowhere.contains("server"), "{nowhere}");
    assert!(refusal(&format!("{table}.proxy.server = \"\"")).is_some(), "{table}");
  }
}
