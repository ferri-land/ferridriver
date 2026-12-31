//! Configuration unit tests.

use super::*;

/// ferridriver's part of a project.
fn own(config: &TestConfig, project: usize) -> ProjectPart {
  ProjectPart::read(&config.run.projects[project]).unwrap().0
}

#[cfg(test)]
mod color_scheme_config_tests {
  use super::{ColorSchemeSetting, ContextConfig};

  fn parse(json: &str) -> ContextConfig {
    serde_json::from_str(json).expect("parse")
  }

  #[test]
  fn null_is_kept_apart_from_an_absent_key() {
    assert_eq!(parse("{}").color_scheme, None);
    assert_eq!(
      parse(r#"{"colorScheme":null}"#).color_scheme,
      Some(ColorSchemeSetting::Null)
    );
    assert_eq!(
      parse(r#"{"colorScheme":"dark"}"#).color_scheme,
      Some(ColorSchemeSetting::Scheme("dark".into()))
    );
  }

  #[test]
  fn an_absent_key_survives_a_round_trip() {
    let written = serde_json::to_string(&parse("{}")).expect("serialize");
    assert_eq!(parse(&written).color_scheme, None);
    let written = serde_json::to_string(&parse(r#"{"colorScheme":null}"#)).expect("serialize");
    assert_eq!(parse(&written).color_scheme, Some(ColorSchemeSetting::Null));
  }

  #[test]
  fn the_fixture_value_is_light_unless_written() {
    assert_eq!(parse("{}").color_scheme_fixture(), Some("light"));
    assert_eq!(parse(r#"{"colorScheme":"dark"}"#).color_scheme_fixture(), Some("dark"));
    assert_eq!(parse(r#"{"colorScheme":null}"#).color_scheme_fixture(), None);
  }
}

#[cfg(test)]
mod reporter_config_tests {
  use std::collections::BTreeMap;

  use super::ReporterConfig;

  fn parse(toml_src: &str) -> Vec<ReporterConfig> {
    #[derive(serde::Deserialize)]
    struct Wrapper {
      reporter: Vec<ReporterConfig>,
    }
    toml::from_str::<Wrapper>(toml_src).expect("parse").reporter
  }

  #[test]
  fn options_beside_the_name_are_options() {
    let parsed = parse(
      r#"
        [[reporter]]
        name = "junit"
        outputFile = "j.xml"
        includeRetries = true
      "#,
    );
    assert_eq!(parsed[0].name, "junit");
    assert_eq!(parsed[0].options["outputFile"], serde_json::json!("j.xml"));
    assert_eq!(parsed[0].options["includeRetries"], serde_json::json!(true));
  }

  #[test]
  fn an_explicit_options_table_still_works_and_wins() {
    let parsed = parse(
      r#"
        [[reporter]]
        name = "junit"
        outputFile = "beside.xml"
        [reporter.options]
        outputFile = "table.xml"
      "#,
    );
    assert_eq!(parsed[0].options["outputFile"], serde_json::json!("table.xml"));
  }

  #[test]
  fn a_bare_string_names_a_reporter_without_options() {
    let parsed = parse(r#"reporter = ["list", "html"]"#);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].name, "list");
    assert!(parsed[1].options.is_empty());
  }

  #[test]
  fn playwright_pairs_name_a_reporter_and_its_options() {
    let parsed = parse(r#"reporter = [["list"], ["junit", { outputFile = "j.xml" }]]"#);
    assert_eq!(parsed[0].name, "list");
    assert!(parsed[0].options.is_empty());
    assert_eq!(parsed[1].name, "junit");
    assert_eq!(parsed[1].options["outputFile"], serde_json::json!("j.xml"));
  }

  #[test]
  fn a_pair_without_a_name_or_with_a_third_entry_is_an_error() {
    #[derive(serde::Deserialize)]
    struct Wrapper {
      reporter: Vec<ReporterConfig>,
    }
    let parse = |src: &str| toml::from_str::<Wrapper>(src).map(|wrapper| wrapper.reporter);
    assert!(parse("reporter = [[{ outputFile = \"x\" }]]\n").is_err());
    assert!(parse("reporter = [[\"list\", {}, {}]]\n").is_err());
  }

  #[test]
  fn a_test_section_takes_playwright_single_values() {
    let config: super::TestConfig = serde_json::from_value(serde_json::json!({
      "reporter": "html",
      "testMatch": "e2e/**/*.spec.ts",
      "testIgnore": "e2e/console/**",
      "projects": [{ "name": "console", "testMatch": "console/*.spec.ts", "testIgnore": ["a/**", "b/**"] }],
    }))
    .expect("parse");
    assert_eq!(config.run.reporter.len(), 1);
    assert_eq!(config.run.reporter[0].name, "html");
    assert_eq!(config.run.test_match, ["e2e/**/*.spec.ts"]);
    assert_eq!(config.run.test_ignore, ["e2e/console/**"]);
    assert_eq!(
      config.run.projects[0].test_match.as_deref(),
      Some(&["console/*.spec.ts".into()][..])
    );
    assert_eq!(config.run.projects[0].test_ignore.as_ref().map(Vec::len), Some(2));
  }

  #[test]
  fn a_missing_name_is_an_error_rather_than_a_nameless_reporter() {
    let parsed = toml::from_str::<BTreeMap<String, Vec<ReporterConfig>>>("[[reporter]]\noutputFile = \"x\"\n");
    assert!(parsed.is_err());
  }
}

#[cfg(test)]
mod expect_config_tests {
  use super::{RunExpect, RunProject, TestConfig};

  fn config(toml_src: &str) -> TestConfig {
    toml::from_str::<TestConfig>(toml_src).expect("parse")
  }

  fn config_error(toml_src: &str) -> String {
    toml::from_str::<TestConfig>(toml_src)
      .expect_err("rejected")
      .to_string()
  }

  #[test]
  fn video_takes_a_mode_or_a_mode_with_its_size() {
    let video = |toml_src: &str| {
      let mut config = config(toml_src);
      config.apply_use_options();
      config.video
    };
    let on = video("[use]\nvideo = \"on\"\n");
    assert_eq!((on.mode, on.width, on.height), (super::VideoMode::On, None, None));
    let sized = video("[use.video]\nmode = \"retain-on-failure\"\nsize = { width = 640, height = 360 }\n");
    assert_eq!(
      (sized.mode, sized.frame_size(Some((1280, 720)))),
      (super::VideoMode::RetainOnFailure, (640, 360))
    );
    assert_eq!(video("").mode, super::VideoMode::Off);
  }

  #[test]
  fn an_unsized_video_follows_the_viewport_within_800_by_800() {
    let video = config("video = \"on\"\n").video;
    assert_eq!(video.frame_size(Some((1280, 720))), (800, 450));
    assert_eq!(video.frame_size(Some((393, 852))), (368, 800));
    assert_eq!(video.frame_size(Some((640, 481))), (640, 480));
    assert_eq!(video.frame_size(None), (800, 600));
  }

  #[test]
  fn workers_take_a_count_a_numeric_string_or_a_percentage() {
    let cpus =
      u32::try_from(std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)).expect("cpus");
    assert_eq!(config("workers = 3\n").run.workers, Some(3));
    assert_eq!(config("workers = \"2\"\n").run.workers, Some(2));
    assert_eq!(config("workers = \"100%\"\n").run.workers, Some(cpus));
    assert_eq!(config("workers = \"1%\"\n").run.workers, Some((cpus / 100).max(1)));
    assert_eq!(super::parse_workers("4x"), Ok(4), "parseInt reads the leading digits");
  }

  #[test]
  fn workers_below_one_or_unreadable_are_refused_with_playwrights_message() {
    assert!(config_error("workers = 0\n").contains("Workers must be a positive number, received 0."));
    assert!(config_error("workers = \"-2\"\n").contains("Workers must be a positive number, received -2."));
    assert!(config_error("workers = \"0%\"\n").contains("Workers must be a positive number, received 0."));
    assert!(config_error("workers = \"many\"\n").contains("Workers many must be a number or percentage."));
    assert!(config_error("workers = 1.5\n").contains("Workers must be a whole number, received 1.5."));
  }

  #[test]
  fn a_project_caps_its_workers_inside_the_runs_budget() {
    let cfg = config("workers = 4\n[[projects]]\nname = \"a\"\nworkers = 2\n[[projects]]\nname = \"b\"\nworkers = 8\n");
    assert_eq!(cfg.merge_project(&cfg.run.projects[0]).unwrap().run.workers, Some(2));
    assert_eq!(cfg.merge_project(&cfg.run.projects[1]).unwrap().run.workers, Some(4));
    assert!(config_error("[[projects]]\nname = \"a\"\nworkers = 0\n").contains("Workers must be a positive number"));
  }

  #[test]
  fn a_project_expect_block_replaces_the_config_one_whole() {
    // The config sets a screenshot budget AND a timeout; the project
    // sets ONLY a timeout. Playwright's `takeFirst` hands back the
    // project's object as-is, so the screenshot budget is NOT inherited
    // (`playwright/src/common/config.ts:201`).
    let cfg = config(
      r"
        [expect]
        timeout = 1200
        [expect.toHaveScreenshot]
        maxDiffPixelRatio = 0.4
      ",
    );
    let project = RunProject {
      name: "narrow".to_string(),
      expect: Some(RunExpect {
        timeout: Some(900),
        ..RunExpect::default()
      }),
      ..RunProject::default()
    };

    let resolved = cfg.merge_project(&project).unwrap();
    assert_eq!(resolved.run.expect.timeout_ms(), 900);
    assert_eq!(
      resolved.matchers.screenshot.max_diff_pixel_ratio, None,
      "a project's expect block replaces the config's whole object, never merges into it"
    );
    // A project with no block of its own does inherit everything.
    let plain = RunProject {
      name: "plain".to_string(),
      ..RunProject::default()
    };
    let inherited = cfg.merge_project(&plain).unwrap();
    assert_eq!(inherited.run.expect.timeout_ms(), 1200);
    assert_eq!(inherited.matchers.screenshot.max_diff_pixel_ratio, Some(0.4));
  }

  #[test]
  fn a_project_block_without_a_timeout_falls_back_to_the_default_not_the_config() {
    let cfg = config("[expect]\ntimeout = 1200\n");
    let project = RunProject {
      name: "p".to_string(),
      expect: Some(RunExpect {
        to_pass: super::ToPassConfig {
          timeout: Some(50),
          intervals: None,
        },
        ..RunExpect::default()
      }),
      ..RunProject::default()
    };
    let resolved = cfg.merge_project(&project).unwrap();
    assert_eq!(resolved.run.expect.to_pass.timeout, Some(50));
    assert_eq!(
      resolved.run.expect.timeout_ms(),
      super::DEFAULT_EXPECT_TIMEOUT_MS,
      "the replaced object is gone, so an unset timeout is Playwright's default"
    );
  }

  #[test]
  fn the_style_path_takes_a_string_or_a_list() {
    let cfg = config(
      r#"
        [expect.toHaveScreenshot]
        stylePath = "a.css"
      "#,
    );
    assert_eq!(
      cfg
        .matchers
        .screenshot
        .style_path
        .as_ref()
        .map(super::StringOrList::to_vec),
      Some(vec!["a.css".to_string()])
    );
    let cfg = config(
      r#"
        [expect.toHaveScreenshot]
        stylePath = ["a.css", "b.css"]
      "#,
    );
    assert_eq!(
      cfg
        .matchers
        .screenshot
        .style_path
        .as_ref()
        .map(super::StringOrList::to_vec),
      Some(vec!["a.css".to_string(), "b.css".to_string()])
    );
  }
}

#[cfg(test)]
mod use_options_tests {
  #[test]
  fn a_viewport_keeps_absence_null_and_size_apart() {
    use crate::browser::ViewportOverride;
    use ferridriver::options::ViewportOption;

    let used = |json: serde_json::Value| serde_json::from_value::<super::ContextConfig>(json);
    let absent = used(serde_json::json!({})).unwrap();
    assert!(absent.viewport.is_none());
    let again = used(serde_json::to_value(absent).unwrap()).unwrap();
    assert!(again.viewport.is_none());
    let disabled = used(serde_json::json!({ "viewport": null })).unwrap();
    assert!(matches!(disabled.viewport, Some(ViewportOverride::Disabled)));
    let sized = used(serde_json::json!({ "viewport": { "width": 412, "height": 823 } })).unwrap();
    let Some(ViewportOverride::Size(size)) = sized.viewport else {
      panic!("expected explicit viewport")
    };
    assert_eq!((size.width, size.height), (412, 823));

    let largest = config("[use]\nviewport = \"maximized\"\n").browser.use_options;
    assert!(largest.viewport_maximized);
    assert_eq!(largest.viewport_option(), ViewportOption::Maximized);
    let written = serde_json::to_value(&largest).unwrap();
    assert_eq!(written.get("viewport"), Some(&serde_json::json!("maximized")));

    assert!(used(serde_json::json!({ "viewport": "fullscreen" })).is_err());
  }

  #[test]
  fn options_that_playwright_spells_in_capitals_are_read() {
    let used = config(
      r#"
        [use]
        baseURL = "https://example.com"
        bypassCSP = true
        ignoreHTTPSErrors = true
        extraHTTPHeaders = { X-Acme = "1" }
      "#,
    )
    .browser
    .use_options;
    assert_eq!(used.base_url.as_deref(), Some("https://example.com"));
    assert_eq!((used.bypass_csp, used.ignore_https_errors), (Some(true), Some(true)));
    assert_eq!(used.extra_http_headers["X-Acme"], "1");
    assert!(used.extra.is_empty(), "{:?}", used.extra);
  }

  use super::{RunProject, TestConfig};

  fn config(toml_src: &str) -> TestConfig {
    toml::from_str::<TestConfig>(toml_src).expect("parse")
  }

  #[test]
  fn http_credentials_take_one_table_or_a_list_of_them() {
    let one = config(
      r#"
        [use]
        httpCredentials = { username = "user", password = "pass" }
      "#,
    );
    let one = &one.browser.use_options.http_credentials;
    assert_eq!(one.len(), 1);
    assert_eq!((one[0].username.as_str(), one[0].origin.as_deref()), ("user", None));

    let many = config(
      r#"
        [[use.httpCredentials]]
        username = "alice"
        password = "secret"
        origin = "https://example.com"

        [[use.httpCredentials]]
        username = "user"
        password = "pass"
      "#,
    );
    let many = &many.browser.use_options.http_credentials;
    assert_eq!(many.len(), 2);
    assert_eq!(many[0].origin.as_deref(), Some("https://example.com"));
    assert_eq!(many[1].username, "user");

    assert!(config("").browser.use_options.http_credentials.is_empty());
  }

  #[test]
  fn a_use_key_no_field_claims_survives_parsing() {
    let cfg = config(
      r#"
        [use]
        locale = "de-DE"
        profile = "guest"
        settings = { depth = 2, tags = ["a"] }
      "#,
    );
    assert_eq!(cfg.browser.use_options.locale.as_deref(), Some("de-DE"));
    assert_eq!(cfg.browser.use_options.extra["profile"], serde_json::json!("guest"));
    assert_eq!(
      cfg.browser.use_options.extra["settings"],
      serde_json::json!({ "depth": 2, "tags": ["a"] })
    );
    // A claimed key is NOT duplicated into the open map.
    assert!(!cfg.browser.use_options.extra.contains_key("locale"));
  }

  #[test]
  fn a_project_overlays_open_keys_one_at_a_time() {
    let cfg = config(
      r#"
        [use]
        profile = "guest"
        theme = "light"

        [[projects]]
        name = "admin"
        [projects.use]
        profile = "admin"
      "#,
    );
    let merged = cfg.merge_project(&cfg.run.projects[0]).unwrap();
    assert_eq!(merged.browser.use_options.extra["profile"], serde_json::json!("admin"));
    // The key the project did not name is still the config's.
    assert_eq!(merged.browser.use_options.extra["theme"], serde_json::json!("light"));
  }

  /// The root config is normalized before projects merge from it; an
  /// engine normalization filled in must still give way to the engine a
  /// project's device names, as Playwright's `browserName` defaults from
  /// `defaultBrowserType`. One the root names itself still wins.
  #[test]
  fn a_mozilla_channel_is_driven_over_bidi() {
    use ferridriver::backend::BackendKind;
    let kinds = |toml: &str| {
      let mut cfg = config(toml);
      cfg.apply_use_options();
      cfg.browser.resolve_kinds().unwrap().0
    };
    assert_eq!(kinds("[use]\nbrowserName = \"firefox\""), BackendKind::Juggler);
    assert_eq!(
      kinds("[use]\nbrowserName = \"firefox\"\nchannel = \"moz-firefox\""),
      BackendKind::Bidi
    );
    assert_eq!(
      kinds("[use]\nbrowserName = \"firefox\"\n[use.launchOptions]\nchannel = \"moz-firefox-beta\""),
      BackendKind::Bidi
    );
  }

  #[test]
  fn a_project_device_picks_the_engine_over_a_defaulted_root() {
    let mut cfg = config(
      r#"
        [[projects]]
        name = "firefox"
        [projects.use]
        defaultBrowserType = "firefox"

        [[projects]]
        name = "webkit"
        [projects.use]
        defaultBrowserType = "webkit"
      "#,
    );
    cfg.apply_use_options();
    let firefox = cfg.merge_project(&cfg.run.projects[0]).unwrap();
    assert_eq!(
      (firefox.browser.browser.as_str(), firefox.browser.backend.as_str()),
      ("firefox", "juggler")
    );
    let webkit = cfg.merge_project(&cfg.run.projects[1]).unwrap();
    assert_eq!(
      (webkit.browser.browser.as_str(), webkit.browser.backend.as_str()),
      ("webkit", "webkit")
    );

    let mut named = config(
      r#"
        [use]
        browserName = "chromium"

        [[projects]]
        name = "firefox-device"
        [projects.use]
        defaultBrowserType = "firefox"
      "#,
    );
    named.apply_use_options();
    assert_eq!(
      named.merge_project(&named.run.projects[0]).unwrap().browser.browser,
      "chromium"
    );
  }

  #[test]
  fn a_project_test_id_attribute_reaches_the_merged_config() {
    let cfg = config(
      r#"
        [use]
        testIdAttribute = "data-testid"

        [[projects]]
        name = "legacy"
        [projects.use]
        testIdAttribute = "data-qa"
      "#,
    );
    let merged = cfg.merge_project(&cfg.run.projects[0]).unwrap();
    assert_eq!(merged.browser.use_options.test_id_attribute.as_deref(), Some("data-qa"));
  }

  #[test]
  fn open_use_keys_covers_every_project() {
    let cfg = config(
      r#"
        [use]
        profile = "guest"

        [[projects]]
        name = "one"
        [projects.use]
        profile = "admin"
        onlyHere = 1

        [[projects]]
        name = "two"
      "#,
    );
    let keys = cfg.open_use_keys();
    assert_eq!(keys, vec!["onlyHere", "profile"]);

    // A project with no `use` contributes nothing.
    let bare = TestConfig {
      run: super::RunConfig {
        projects: vec![RunProject::default()],
        ..super::RunConfig::default()
      },
      ..TestConfig::default()
    };
    assert_eq!(bare.open_use_keys(), [] as [String; 0]);
  }
}

#[cfg(test)]
mod location_tests {
  use super::TestLocation;

  #[test]
  fn a_trailing_line_and_column_are_a_location() {
    assert_eq!(
      TestLocation::parse("tests/cart.spec.ts:12"),
      Some(TestLocation {
        file: "tests/cart.spec.ts".into(),
        line: 12,
        column: None,
      })
    );
    assert_eq!(
      TestLocation::parse("tests/cart.spec.ts:12:5"),
      Some(TestLocation {
        file: "tests/cart.spec.ts".into(),
        line: 12,
        column: Some(5),
      })
    );
  }

  #[test]
  fn a_plain_path_or_glob_is_not() {
    assert_eq!(TestLocation::parse("tests/**/*.spec.ts"), None);
    assert_eq!(TestLocation::parse("tests/a:b.spec.ts"), None);
    assert_eq!(TestLocation::parse(":12"), None);
  }
}

#[cfg(test)]
mod firefox_user_prefs_tests {
  use super::{RunProject, TestConfig};

  #[test]
  fn the_launch_options_of_a_project_replace_those_of_the_suite() {
    let suite: TestConfig =
      serde_json::from_str(r#"{"use":{"launchOptions":{"slowMo":5,"firefoxUserPrefs":{"layout.frame_rate":30}}}}"#)
        .expect("suite");
    let project: RunProject = serde_json::from_str(
      r#"{"name":"bidi","use":{"browserName":"firefox","backend":"bidi","launchOptions":{"firefoxUserPrefs":{"dom.webnotifications.enabled":false}}}}"#,
    )
    .expect("project");
    let merged = suite.merge_project(&project).unwrap();
    let launch = merged.browser.launch_options();
    let prefs = launch.firefox_user_prefs.expect("preferences");
    assert_eq!(prefs.keys().collect::<Vec<_>>(), ["dom.webnotifications.enabled"]);
    assert_eq!(launch.slow_mo, None);
    assert_eq!(merged.browser.backend, "bidi");
  }

  #[test]
  fn the_browser_section_starts_the_browser_that_it_describes() {
    let mut suite: TestConfig = serde_json::from_str(
      r#"{"use":{"launchOptions":{"args":["--own"]}},"projects":[{"name":"a"},{"name":"b","use":{"browserName":"firefox"}}]}"#,
    )
    .expect("suite");
    suite.browser.section = serde_json::from_str(
      r#"{"executablePath":"/opt/acme/chrome","args":["--shared"],"env":{"TZ":"UTC"},"browser":"chromium"}"#,
    )
    .expect("section");
    let launch = |project: usize| {
      let merged = suite.merge_project(&suite.run.projects[project]).unwrap();
      let launch = merged.browser.launch_options();
      (launch.executable_path, launch.args, launch.env.map(|env| env.len()))
    };
    let shared = vec!["--shared".to_owned(), "--own".to_owned()];
    assert_eq!(launch(0), (Some("/opt/acme/chrome".into()), shared, Some(1)));
    assert_eq!(
      launch(1),
      (None, vec!["--own".into()], Some(1)),
      "a path and flags of Chromium say nothing to Firefox"
    );
  }

  #[test]
  fn a_project_of_another_browser_does_not_take_the_protocol_of_the_suite() {
    let suite: TestConfig = serde_json::from_str(
      r#"{"use":{"backend":"cdp-ws"},"projects":[
        {"name":"same","use":{"browserName":"chromium"}},
        {"name":"other","use":{"browserName":"webkit"}},
        {"name":"device","use":{"defaultBrowserType":"webkit"}}]}"#,
    )
    .expect("suite");
    let engine = |project: usize| {
      let merged = suite.merge_project(&suite.run.projects[project]).unwrap();
      (merged.browser.browser, merged.browser.backend)
    };
    assert_eq!(engine(0), ("chromium".into(), "cdp-ws".into()));
    assert_eq!(engine(1), ("webkit".into(), "webkit".into()));
    assert_eq!(engine(2), ("chromium".into(), "cdp-ws".into()));
  }

  #[test]
  fn every_project_launches_behind_the_proxy_of_the_section_unless_it_names_one() {
    let mut suite: TestConfig = serde_json::from_str(
      r#"{"projects":[{"name":"a"},{"name":"b","use":{"browserName":"firefox"}},
        {"name":"c","use":{"launchOptions":{"proxy":{"server":"http://127.0.0.1:3129"}}}}]}"#,
    )
    .expect("suite");
    suite.browser.section =
      serde_json::from_str(r#"{"proxy":{"server":"http://127.0.0.1:3128","username":"acme","password":"secret"}}"#)
        .expect("section");
    let servers: Vec<_> = suite
      .run
      .projects
      .iter()
      .map(|project| {
        let proxy = suite.merge_project(project).unwrap().browser.launch_options().proxy;
        proxy.map(|proxy| (proxy.server, proxy.username))
      })
      .collect();
    let of_section = Some(("http://127.0.0.1:3128".to_owned(), Some("acme".to_owned())));
    assert_eq!(
      servers,
      [
        of_section.clone(),
        of_section,
        Some(("http://127.0.0.1:3129".to_owned(), None))
      ]
    );
  }

  #[test]
  fn the_command_line_wins_over_every_project() {
    let mut suite: TestConfig = serde_json::from_str(
      r#"{"projects":[{"name":"a","use":{"browserName":"webkit","headless":true,"launchOptions":{"slowMo":5}}}]}"#,
    )
    .expect("suite");
    suite.command_line.use_options.browser_name = Some("firefox".into());
    suite.command_line.use_options.headless = Some(false);
    suite.command_line.executable_path = Some("/opt/acme/firefox".into());
    let merged = suite.merge_project(&suite.run.projects[0]).unwrap();
    let launch = merged.browser.launch_options();
    assert_eq!(
      (merged.browser.browser.as_str(), merged.browser.headless),
      ("firefox", false)
    );
    assert_eq!(launch.executable_path.as_deref(), Some("/opt/acme/firefox"));
    assert_eq!(launch.slow_mo, Some(5));
  }
}

#[cfg(test)]
mod bdd_patterns_config_tests {
  use super::TestConfig;

  fn config(value: serde_json::Value) -> TestConfig {
    serde_json::from_value(value).expect("a config")
  }

  #[test]
  fn a_list_of_files_may_be_one() {
    let one = config(serde_json::json!({ "testMatch": "e2e/*.feature", "bdd": { "steps": "steps/*.ts" } }));
    let many = config(serde_json::json!({ "testMatch": ["e2e/*.feature"], "bdd": { "steps": ["steps/*.ts"] } }));
    for read in [&one, &many] {
      assert_eq!(read.run.test_match[0].to_string(), "e2e/*.feature");
      assert_eq!(read.bdd.steps, ["steps/*.ts"]);
    }
    let again = config(serde_json::to_value(&one).expect("written"));
    assert_eq!(again.bdd, one.bdd);
    let nulled = config(serde_json::json!({ "bdd": { "steps": null } }));
    assert_eq!(nulled.bdd.steps, [] as [String; 0]);
  }

  #[test]
  fn a_project_has_the_files_and_the_steps_that_it_names() {
    let config = config(serde_json::json!({
      "testMatch": "features/**/*.feature",
      "bdd": { "steps": "steps/base.ts", "strict": false },
      "projects": [
        { "name": "smoke", "testMatch": "features/smoke.feature", "bdd": { "steps": ["steps/smoke.ts"] } },
        { "name": "inherited" },
      ],
    }));
    let of = |project: usize| {
      let merged = config.merge_project(&config.run.projects[project]).expect("merged");
      (
        merged.run.test_match[0].to_string(),
        merged.bdd.steps,
        merged.bdd.strict,
      )
    };
    assert_eq!(
      of(0),
      ("features/smoke.feature".into(), vec!["steps/smoke.ts".into()], false)
    );
    assert_eq!(
      of(1),
      ("features/**/*.feature".into(), vec!["steps/base.ts".into()], false)
    );
    assert!(super::own(&config, 1).bdd.is_none());
  }

  #[test]
  fn a_key_that_bdd_does_not_have_is_told_of_where_it_is() {
    let table = serde_json::json!({
      "bdd": { "step": 1 },
      "projects": [{ "name": "a", "bdd": { "tag": "@x" } }],
    });
    let (_, unknown) = TestConfig::read(&table).expect("read");
    assert_eq!(unknown, ["bdd.step", "projects.0.bdd.tag"]);
  }

  #[test]
  fn project_headless_inherits_parent_when_omitted_and_overrides_when_set() {
    fn is_headless(config: &TestConfig, project: usize) -> bool {
      let project = &config.run.projects[project];
      config.merge_project(project).unwrap().browser.headless
    }
    let headed_parent: TestConfig = toml::from_str(
      r#"
        [use]
        headless = false

        [[projects]]
        name = "firefox-inherit"
        [projects.use]
        browserName = "firefox"

        [[projects]]
        name = "firefox-explicit-headless"
        [projects.use]
        browserName = "firefox"
        headless = true

        [[projects]]
        name = "use-explicit-headless"
        [projects.use]
        headless = true
      "#,
    )
    .expect("parse headed parent");
    assert_eq!(headed_parent.browser.use_options.headless, Some(false));
    assert_eq!(
      super::own(&headed_parent, 0)
        .use_options
        .expect("the project's options")
        .headless,
      None
    );
    assert!(
      !is_headless(&headed_parent, 0),
      "omitting headless must inherit parent headless=false"
    );
    assert!(
      is_headless(&headed_parent, 1),
      "explicit headless=true must override parent headless=false"
    );
    assert!(
      is_headless(&headed_parent, 2),
      "explicit use.headless=true on a project must override parent headless=false"
    );

    let headless_parent: TestConfig = toml::from_str(
      r#"
        [use]
        headless = true

        [[projects]]
        name = "firefox-inherit"
        [projects.use]
        browserName = "firefox"

        [[projects]]
        name = "firefox-explicit-headed"
        [projects.use]
        browserName = "firefox"
        headless = false

        [[projects]]
        name = "use-explicit-headed"
        [projects.use]
        headless = false
      "#,
    )
    .expect("parse headless parent");
    assert!(
      is_headless(&headless_parent, 0),
      "omitting headless must inherit parent headless=true"
    );
    assert!(
      !is_headless(&headless_parent, 1),
      "explicit headless=false must override parent headless=true"
    );
    assert!(
      !is_headless(&headless_parent, 2),
      "explicit use.headless=false on a project must override parent headless=true"
    );

    // JSON round-trip preserves omitted `headless` on projects.
    let round_trip: TestConfig =
      serde_json::from_value(serde_json::to_value(&headed_parent).expect("serialize")).expect("round-trip");
    assert_eq!(
      super::own(&round_trip, 0)
        .use_options
        .expect("the project's options")
        .headless,
      None
    );
    assert!(!is_headless(&round_trip, 0));
  }

  #[test]
  fn projects_differing_only_in_use_browser_name_resolve_distinct_engines() {
    let mut cfg: TestConfig = toml::from_str(
      r#"
        [[projects]]
        name = "chromium"
        [projects.use]
        browserName = "chromium"

        [[projects]]
        name = "firefox"
        [projects.use]
        browserName = "firefox"

        [[projects]]
        name = "webkit"
        [projects.use]
        browserName = "webkit"
      "#,
    )
    .expect("parse multi-project config");
    // Root config is normalized before projects merge from it (defaulting to chromium/cdp-pipe).
    cfg.apply_use_options();
    assert_eq!(
      (cfg.browser.browser.as_str(), cfg.browser.backend.as_str()),
      ("chromium", "cdp-pipe")
    );

    let chromium = cfg.merge_project(&cfg.run.projects[0]).unwrap();
    assert_eq!(
      (chromium.browser.browser.as_str(), chromium.browser.backend.as_str()),
      ("chromium", "cdp-pipe")
    );
    assert!(chromium.browser.resolve_kinds().is_ok());

    let firefox = cfg.merge_project(&cfg.run.projects[1]).unwrap();
    assert_eq!(
      (firefox.browser.browser.as_str(), firefox.browser.backend.as_str()),
      ("firefox", "juggler")
    );
    assert!(firefox.browser.resolve_kinds().is_ok());

    let webkit = cfg.merge_project(&cfg.run.projects[2]).unwrap();
    assert_eq!(
      (webkit.browser.browser.as_str(), webkit.browser.backend.as_str()),
      ("webkit", "webkit")
    );
    assert!(webkit.browser.resolve_kinds().is_ok());
  }

  #[test]
  fn client_certificates_and_ca_certs_deserialize_merge_and_anchor_paths() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg_path = dir.path().join("ferridriver.toml");
    let inline_pem = "-----BEGIN CERTIFICATE-----\\nAAAA\\n-----END CERTIFICATE-----";
    std::fs::write(
      &cfg_path,
      format!(
        r#"
[test.use]
caCerts = ["certs/root.pem", "{inline_pem}"]

[[test.use.clientCertificates]]
origin = "https://api.internal:8443"
certPath = "certs/client.crt"
keyPath = "certs/client.key"

[[test.projects]]
name = "override"
[test.projects.use]
caCerts = ["certs/project-ca.pem"]
"#
      ),
    )
    .expect("write ferridriver.toml");

    let mut opts = crate::layer::LoadOptions::isolated(dir.path());
    opts.explicit = Some(cfg_path);
    let resolved = crate::layer::resolve(&opts).expect("resolve config");
    let test = &resolved.config.test;

    assert_eq!(test.browser.use_options.ca_certs.len(), 2);
    assert_eq!(
      test.browser.use_options.ca_certs[0],
      dir.path().join("certs").join("root.pem").to_string_lossy()
    );
    assert_eq!(
      test.browser.use_options.ca_certs[1], "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----",
      "inline PEM entries must not be rewritten as paths"
    );

    assert_eq!(test.browser.use_options.client_certificates.len(), 1);
    let cc = &test.browser.use_options.client_certificates[0];
    assert_eq!(cc.origin, "https://api.internal:8443");
    assert_eq!(
      cc.cert_path.as_deref(),
      Some(dir.path().join("certs").join("client.crt").as_path())
    );
    assert_eq!(
      cc.key_path.as_deref(),
      Some(dir.path().join("certs").join("client.key").as_path())
    );

    let merged = test.merge_project(&test.run.projects[0]).unwrap();
    assert_eq!(
      merged.browser.use_options.ca_certs,
      vec![
        dir
          .path()
          .join("certs")
          .join("project-ca.pem")
          .to_string_lossy()
          .into_owned()
      ]
    );
    assert_eq!(
      merged.browser.use_options.client_certificates.len(),
      1,
      "unset project clientCertificates inherits parent's list"
    );
  }
}

#[cfg(test)]
mod mocks_config_tests {
  use std::path::{Path, PathBuf};

  use super::{MockNotFoundConfig, MocksConfig, ProjectPart, RunProject, TestConfig};

  #[test]
  fn deserializes_full_test_mocks_table_from_toml() {
    let cfg: TestConfig = toml::from_str(
      r#"
      [mocks]
      dir = "./mocks"
      files = ["fixtures/api.yaml", "recordings/session.har.gz"]
      url = "**/api/**"
      notFound = { status = 404, body = "not mocked" }
      preserveLatency = false
      trackUnmatched = true
      "#,
    )
    .expect("parse [mocks]");

    let mocks = cfg.mocks.expect("mocks present");
    assert!(!mocks.is_empty());
    assert_eq!(mocks.dir, Some(PathBuf::from("./mocks")));
    assert_eq!(
      mocks.files,
      vec![
        PathBuf::from("fixtures/api.yaml"),
        PathBuf::from("recordings/session.har.gz"),
      ]
    );
    assert_eq!(mocks.url.as_deref(), Some("**/api/**"));
    assert_eq!(
      mocks.not_found,
      Some(MockNotFoundConfig::Status {
        status: 404,
        body: Some("not mocked".into()),
      })
    );
    assert_eq!(mocks.preserve_latency, Some(false));
    assert!(mocks.track_unmatched);
  }

  #[test]
  fn not_found_supports_strings_codes_and_tables_and_round_trips() {
    let parse = |line: &str| -> MockNotFoundConfig {
      let cfg: MocksConfig = toml::from_str(line).expect("parse notFound");
      cfg.not_found.expect("not_found set")
    };

    assert_eq!(parse("notFound = \"continue\"\n"), MockNotFoundConfig::Continue);
    assert_eq!(
      parse("notFound = \"abort\"\n"),
      MockNotFoundConfig::Abort { reason: None }
    );
    assert_eq!(
      parse("notFound = 503\n"),
      MockNotFoundConfig::Status {
        status: 503,
        body: None,
      }
    );
    assert_eq!(
      parse("notFound = \"404\"\n"),
      MockNotFoundConfig::Status {
        status: 404,
        body: None,
      }
    );
    assert_eq!(
      parse("notFound = { mode = \"abort\", reason = \"connectionrefused\" }\n"),
      MockNotFoundConfig::Abort {
        reason: Some("connectionrefused".into()),
      }
    );
    assert_eq!(
      parse("notFound = { status = 418, body = \"teapot\" }\n"),
      MockNotFoundConfig::Status {
        status: 418,
        body: Some("teapot".into()),
      }
    );

    // JSON round-trip (used by profile merging and config inspection).
    for variant in [
      MockNotFoundConfig::Continue,
      MockNotFoundConfig::Abort { reason: None },
      MockNotFoundConfig::Abort {
        reason: Some("timedout".into()),
      },
      MockNotFoundConfig::Status {
        status: 404,
        body: None,
      },
      MockNotFoundConfig::Status {
        status: 502,
        body: Some("bad gateway".into()),
      },
    ] {
      let val = serde_json::to_value(&variant).expect("serialize");
      let back: MockNotFoundConfig = serde_json::from_value(val).expect("deserialize");
      assert_eq!(back, variant);
    }

    assert!(toml::from_str::<MocksConfig>("notFound = \"explode\"\n").is_err());
    assert!(toml::from_str::<MocksConfig>("notFound = 999\n").is_err());
    assert!(toml::from_str::<MocksConfig>("notFound = { unknown = 1 }\n").is_err());
  }

  #[test]
  fn is_empty_and_validation_checks() {
    let empty = MocksConfig::default();
    assert!(empty.is_empty());
    assert!(empty.validate().is_ok());

    let invalid_url = MocksConfig {
      dir: Some(PathBuf::from("./mocks")),
      url: Some("   ".into()),
      ..MocksConfig::default()
    };
    assert!(!invalid_url.is_empty());
    assert!(invalid_url.validate().is_err());
  }

  #[test]
  fn merge_project_overrides_mocks_and_resolves_relative_paths_against_config_dir() {
    let mut base: TestConfig = toml::from_str(
      r#"
      [mocks]
      dir = "./mocks"
      files = ["base.yaml", "/abs/shared.har"]
      url = "**/api/**"
      notFound = "abort"

      [[projects]]
      name = "inherit"

      [[projects]]
      name = "override"
      [projects.mocks]
      dir = "../alt-mocks"
      files = ["override.json"]
      notFound = { status = 404 }
      trackUnmatched = true
      "#,
    )
    .expect("parse");
    base.run.config_dir = Some(PathBuf::from("/workspace/app"));

    // Project without mocks inherits base mocks and resolves relative paths.
    let inherited = base.merge_project(&base.run.projects[0]).unwrap();
    let im = inherited.mocks.expect("inherited mocks");
    assert_eq!(im.dir, Some(PathBuf::from("/workspace/app/mocks")));
    assert_eq!(
      im.files,
      vec![
        PathBuf::from("/workspace/app/base.yaml"),
        PathBuf::from("/abs/shared.har"),
      ]
    );
    assert_eq!(im.url.as_deref(), Some("**/api/**"));
    assert_eq!(im.not_found, Some(MockNotFoundConfig::Abort { reason: None }));

    // Project with mocks overrides whole block and resolves against config_dir.
    let overridden = base.merge_project(&base.run.projects[1]).unwrap();
    let om = overridden.mocks.expect("overridden mocks");
    assert_eq!(om.dir, Some(PathBuf::from("/workspace/alt-mocks")));
    assert_eq!(om.files, vec![PathBuf::from("/workspace/app/override.json")]);
    assert_eq!(om.url, None);
    assert_eq!(
      om.not_found,
      Some(MockNotFoundConfig::Status {
        status: 404,
        body: None,
      })
    );
    assert!(om.track_unmatched);

    // Project with empty mocks disables inherited mocks via resolved_mocks().
    let live = ProjectPart {
      mocks: Some(MocksConfig::default()),
      ..ProjectPart::default()
    };
    let live = live
      .write(RunProject {
        name: "live".into(),
        ..RunProject::default()
      })
      .unwrap();
    let disabled = base.merge_project(&live).unwrap();
    assert!(disabled.resolved_mocks().is_none());
  }

  #[test]
  fn layer_resolve_anchors_mocks_paths_without_warnings() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg_path = dir.path().join("ferridriver.toml");
    std::fs::write(
      &cfg_path,
      r#"
[test.mocks]
dir = "./mocks"
files = ["extra/ws.yaml", "recordings/traffic.har.zip"]
url = "**/api/**"
notFound = "continue"
preserveLatency = false
trackUnmatched = true

[[test.projects]]
name = "billing"
[test.projects.mocks]
dir = "./billing-mocks"
files = ["billing.yaml"]
notFound = { status = 503, body = "billing mocked off" }
"#,
    )
    .expect("write ferridriver.toml");

    let mut opts = crate::layer::LoadOptions::isolated(dir.path());
    opts.explicit = Some(cfg_path);
    let resolved = crate::layer::resolve(&opts).expect("resolve");
    assert!(resolved.warnings.is_empty(), "warnings: {:?}", resolved.warnings);

    let root = resolved.config.test.mocks.as_ref().expect("root mocks");
    assert_eq!(root.dir.as_deref(), Some(dir.path().join("mocks").as_path()));
    assert_eq!(
      root.files,
      vec![
        dir.path().join("extra/ws.yaml"),
        dir.path().join("recordings/traffic.har.zip"),
      ]
    );

    let billing = resolved
      .config
      .test
      .merge_project(&resolved.config.test.run.projects[0])
      .unwrap();
    let bm = billing.resolved_mocks().expect("billing mocks");
    assert_eq!(bm.dir.as_deref(), Some(dir.path().join("billing-mocks").as_path()));
    assert_eq!(bm.files, vec![dir.path().join("billing.yaml")]);
    assert_eq!(
      bm.not_found,
      Some(MockNotFoundConfig::Status {
        status: 503,
        body: Some("billing mocked off".into()),
      })
    );
    assert_eq!(
      bm.resolved_against(Some(Path::new("/other"))).dir.as_deref(),
      Some(dir.path().join("billing-mocks").as_path()),
      "already-anchored absolute paths stay unchanged"
    );
  }

  #[test]
  fn file_and_title_patterns_take_regular_expressions() {
    let config: TestConfig = serde_json::from_value(serde_json::json!({
      "testMatch": [{ "regExp": "log\\.spec\\.ts", "flags": "i" }, "e2e/*.ts"],
      "testIgnore": { "regExp": "slow" },
      "grep": { "regExp": "@smoke", "flags": "gi" },
      "projects": [{ "name": "a", "grepInvert": [{ "regExp": "a" }, "b"] }],
    }))
    .expect("config");
    assert_eq!(config.run.test_match[0].to_string(), r"/log\.spec\.ts/i");
    assert_eq!(config.run.test_match[1], "e2e/*.ts");
    assert_eq!(config.run.test_ignore[0].to_string(), "/slow/");
    assert_eq!(config.run.config_grep.as_deref(), Some("(?i:@smoke)"));
    assert_eq!(config.run.projects[0].grep_invert.as_deref(), Some("(?:a)|(?:b)"));
    let two: TestConfig =
      serde_json::from_value(serde_json::json!({ "testMatch": ["a", "b"], "grep": ["a", "b"] })).expect("lists");
    assert_eq!(two.run.test_match, ["a", "b"]);
    assert_eq!(two.run.config_grep.as_deref(), Some("(?:a)|(?:b)"));
    let error = serde_json::from_value::<TestConfig>(serde_json::json!({ "testMatch": 1 })).err();
    let error = error.expect("a number is no pattern").to_string();
    assert!(error.contains("a glob, a regular expression"), "{error}");
  }
}

#[test]
fn contexts_are_prepared_ahead_where_that_pays_unless_said_otherwise() {
  let ahead = |browser: &str, asked: Option<u32>| {
    let mut config = TestConfig {
      context_prewarm: asked,
      ..TestConfig::default()
    };
    config.browser.browser = browser.to_string();
    config.contexts_ahead()
  };
  assert_eq!(TestConfig::default().contexts_ahead(), 1);
  assert_eq!(
    ["chromium", "webkit", "firefox"].map(|browser| ahead(browser, None)),
    [1, 1, 0]
  );
  assert_eq!(ahead("chromium", Some(0)), 0);
  assert_eq!(ahead("firefox", Some(2)), 2);
  let recycling = TestConfig {
    context_reuse: true,
    ..TestConfig::default()
  };
  assert_eq!(recycling.contexts_ahead(), 0);
}

#[cfg(test)]
mod two_part_tests {
  use super::{ProjectPart, TestConfig};

  fn read(table: &serde_json::Value) -> Result<(TestConfig, Vec<String>), super::ReadError> {
    TestConfig::read(table)
  }

  #[test]
  fn a_key_is_unknown_when_neither_part_claims_it() {
    let (config, unknown) = read(&serde_json::json!({
      "timeout": 5, "nope": 1,
      "reportSlowTests": { "max": 1, "nope": 1 },
      "browser": { "headless": false }, "use": { "headless": false },
      "expect": { "timeout": 7, "toHaveScreenshot": { "threshold": 0.1, "nope": 1 }, "nope": {} },
      "projects": [{ "name": "a", "timeout": 1, "webServer": { "port": 80, "nope": 1 }, "tags": "@a", "nope": 1 }],
    }))
    .unwrap();
    assert_eq!(
      unknown,
      [
        "browser",
        "expect.nope",
        "expect.toHaveScreenshot.nope",
        "nope",
        "projects.0.nope",
        "projects.0.tags",
        "projects.0.webServer.nope",
        "reportSlowTests.nope",
      ]
    );
    assert_eq!(
      (config.run.timeout, config.browser.use_options.headless),
      (5, Some(false))
    );
    assert_eq!(config.matchers.screenshot.threshold, Some(0.1));
  }

  #[test]
  fn an_error_names_its_key_in_either_part() {
    let message = |table: serde_json::Value| read(&table).unwrap_err().to_string();
    let at = |table, key: &str| assert!(message(table).starts_with(&format!("{key}: ")), "{key}");
    at(serde_json::json!({ "timeout": "x" }), "timeout");
    at(serde_json::json!({ "use": { "headless": 3 } }), "use.headless");
    at(serde_json::json!({ "shard": { "current": 3, "total": 2 } }), "shard");
    at(
      serde_json::json!({ "expect": { "toHaveScreenshot": { "threshold": "x" } } }),
      "expect.toHaveScreenshot.threshold",
    );
    at(
      serde_json::json!({ "projects": [{ "name": "a" }, { "name": "b", "use": { "headless": 3 } }] }),
      "projects.1.use.headless",
    );
  }

  #[test]
  fn what_is_written_reads_the_same() {
    let table = serde_json::json!({
      "timeout": 5, "testMatch": ["a.ts", { "regExp": "b$" }], "bdd": { "tags": "@a" },
      "use": { "headless": false, "locale": "de", "role": "admin" },
      "expect": { "timeout": 7, "toHaveScreenshot": { "threshold": 0.1 } },
      "projects": [{ "name": "a", "use": { "locale": "fr" }, "bdd": { "steps": ["s"] }, "expect": { "toMatchSnapshot": { "threshold": 0.2 } } }],
    });
    let (config, _) = read(&table).unwrap();
    let written = serde_json::to_value(&config).unwrap();
    let (again, unknown) = read(&written).unwrap();
    assert_eq!(unknown, [] as [String; 0]);
    assert_eq!(serde_json::to_value(&again).unwrap(), written);
    let merged = again.merge_project(&again.run.projects[0]).unwrap();
    assert_eq!(merged.browser.use_options.locale.as_deref(), Some("fr"));
    assert_eq!(merged.browser.use_options.extra["role"], "admin");
    assert_eq!(merged.run.use_options["role"], "admin");
    assert_eq!(merged.matchers.snapshot.threshold, Some(0.2));
    assert_eq!(merged.matchers.screenshot.threshold, None);
    assert_eq!(
      (merged.bdd.steps, merged.bdd.tags),
      (vec!["s".to_owned()], Some("@a".to_owned()))
    );
    assert_eq!(ProjectPart::read(&again.run.projects[0]).unwrap().1, [] as [String; 0]);
  }
}
