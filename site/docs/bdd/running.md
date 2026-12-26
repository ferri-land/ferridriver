---
title: Running BDD Tests
description: Run Gherkin features with ferridriver test or cargo test, with tag expressions, UI and debug modes, sharding, and 20+ built-in reporters.
---

# Running BDD tests

`ferridriver test` runs feature files beside specs and tests in Rust, with the same workers, retries, sharding and reporters. A Rust binary with `bdd_main!` runs them under `cargo test` too.

## `ferridriver test`

Built-in steps, steps in TypeScript or JavaScript, and `playwright.config.ts` suites need neither Node.js nor Bun:

```bash title="terminal"
# Every test of the config, or of playwright.config.ts or cucumber.js
ferridriver test

# Only some features
ferridriver test tests/features/

# A tag expression, and more than one reporter
ferridriver test tests/features/ \
  --tag '@smoke and not @wip' \
  --workers 4 \
  --reporter terminal \
  --reporter junit=junit.xml

# A single scenario or Examples row by line number
ferridriver test tests/features/checkout.feature:14
```

The configuration names the features in `testMatch`, and their steps in `[test.bdd]`:

```toml title="ferridriver.toml"
[test]
testMatch = ["tests/features/**/*.feature"]

[test.bdd]
steps = ["tests/steps/**/*.ts"]
```

`--steps GLOB` takes the place of `steps` for one run. Without either, features run on the built-in steps and no JavaScript is started. With `extensions` configured and no `steps`, `steps/**/*.{js,ts}` and `step_definitions/**/*.{js,ts}` are looked for.

To scaffold a new BDD workspace with sample features, steps, and config, run:

```bash title="terminal"
ferridriver init --bdd
```

### Flags that matter for features

All flags of [`ferridriver test`](/cli/ferridriver#ferridriver-test) work for them. These are the ones to know:

| Flag | Description |
| --- | --- |
| `--tag EXPR` | Only scenarios with these tags, such as `@smoke and not @wip` |
| `-g`, `--grep REGEX` | Only scenarios whose title matches |
| `--dry-run` | Match every step without a browser or web server. Undefined and ambiguous steps fail |
| `--list` | List the scenarios, with their undefined or ambiguous steps |
| `--list-steps` | List every step definition, built in or yours, with its kind, expression and place |
| `-p`, `--profile NAME` | Use `[test.profiles.NAME]`, or that profile of a [`cucumber.js`](/concepts/migrating-from-cucumber) |

How they run (`strict`, `language`, `stepTimeout`, `retryTags`, `worldParameters`, `isolate`, ...) is said in [`[test.bdd]`](/test-runner/config#feature-files). For one run, the environment has any of them:

```bash title="terminal"
FERRIDRIVER_TEST__BDD__STRICT=false ferridriver test tests/features/
```

## Rust / `cargo test`

Create a harness-free integration test with `bdd_main!()`:

```rust title="tests/bdd.rs"
ferridriver_bdd::bdd_main!();
```

```toml title="Cargo.toml"
[[test]]
name = "bdd"
path = "tests/bdd.rs"
harness = false

[dev-dependencies]
ferridriver-bdd  = "0.9"
ferridriver-test = "0.9"
```

Pass a closure to serve the app under test in process, as [`ferridriver_test::main!`](/test-runner/rust#harness) does. Relative URLs in steps resolve against it:

```rust title="tests/bdd.rs"
use ferridriver_test::AppServer;

ferridriver_bdd::bdd_main!(|harness| {
    harness
        .serve(|| AppServer::spawn_tcp(|listener, shutdown| async move {
            axum::serve(listener, my_app::router(my_app::AppState::default()))
                .with_graceful_shutdown(shutdown)
                .await
        }))
        .run()
});
```

Leave `harness = false` out and `cargo test` fails with one test, `harness_is_not_disabled`, that says so.

```bash title="terminal"
cargo test --test bdd -- -j 4 --tag '@smoke and not @wip'
```

With `[test.rust]` in the configuration, `ferridriver test` builds this binary too. The features that it runs are left to it, since the steps are there.

Tests run headless by default; pass `--headed` to watch execution in a visible browser window.

`cargo nextest run --test bdd` works too: each scenario is a test named `<Feature>::<Scenario>` with a process and a browser of its own, and a `@serial` feature is one test, `<Feature> (serial)`. See [cargo nextest](/test-runner/rust#cargo-nextest) for what separate processes change.

## Reporters

Ferridriver supports all core test-runner reporters alongside BDD-specific formatters:

| Reporter | Output |
| --- | --- |
| `terminal` / `list` | Gherkin-formatted hierarchy with colors (default) |
| `line` | Single-line live progress updating in place |
| `dot` | One status character per scenario |
| `progress` | Compact progress summary |
| `json` | Machine-readable JSON (`results.json`) |
| `junit` | JUnit XML for CI dashboards (`junit.xml`) |
| `html` | Self-contained HTML report (`report.html`) |
| `blob` | Sharded run archive for merging (`report.zip`) |
| `stream` | Live NDJSON event stream (`stdout`, `stderr`, `fd:3`, or a file path) |
| `markdown` | Markdown test summary (`report.md`) |
| `tap` / `tap-flat` | Test Anything Protocol output (nested or flat) |
| `teamcity` | TeamCity service messages |
| `ctrf` | Common Test Report Format JSON (`ctrf-report.json`) |
| `cucumber-json` / `cucumber` | Cucumber JSON document for Cucumber dashboards (`cucumber.json`) |
| `cucumber-html` | Cucumber's HTML report (`cucumber.html`) |
| `messages` / `ndjson` | Cucumber Messages NDJSON stream (`cucumber-messages.ndjson`) |
| `perfetto` | Perfetto timeline trace (`perfetto.json`) |
| `allure` | Allure results directory (`allure-results/`) |
| `usage` | Step expression call counts and duration statistics |
| `rerun` | Failed scenario `file:line` list (`@rerun.txt`) |
| `github` | GitHub Actions inline annotations |
| `null` / `empty` | Suppress reporter output |

Repeat `--reporter` to combine multiple formatters, and use `name=target` syntax to direct any file or stream reporter to a specific path or sink:

```bash title="terminal"
ferridriver test \
  --reporter line \
  --reporter junit=reports/junit.xml \
  --reporter cucumber-json=reports/cucumber.json \
  --reporter stream=stderr
```

Without an explicit target, file reporters write into the run's output directory. You can also configure output paths and reporter options with `[[test.reporter]]` in [test configuration](/test-runner/config), via `FERRIDRIVER_<NAME>_OUTPUT_FILE`, or with [custom reporters](/test-runner/reporters).

### The `messages` stream

`messages` writes [Cucumber Messages](https://github.com/cucumber/messages), the format Cucumber's own tools read: the features and their source, the scenarios made of them, every definition and hook, and for each attempt the result of each hook and step with what it attached. It is tested against Cucumber's [Compatibility Kit](https://github.com/cucumber/compatibility-kit).

### The `cucumber-json` document

`cucumber-json` emits the standard Cucumber JSON schema consumed by ecosystem tools: each feature includes `id`, `line`, `description`, and `tags[]` (with line numbers); each element carries `id` (`feature;rule;scenario`), `keyword`, `line`, and `description`; and each step includes `line`, `arguments` (data tables as `{rows:[{cells}]}`, doc strings as `{content, line}`), and `result.duration` in nanoseconds. Hooks appear as `hidden` steps with keyword `Before` or `After`.

Feature entries are keyed on both the file and the project, so a multi-project run emits one entry per project (with the project name in `id`) rather than merging them.

| Option | Default | Effect |
| --- | --- | --- |
| `skipAttachments` | `true` | Set `false` to embed attachment bodies as base64 `embeddings`, or list the types to leave out |
| `addProjectToFeatureName` | `false` | Include the project name in the feature's `name` in addition to its `id` |
| `addMetadata` | unset | `"object"` or `"list"` — attach `{Project, Browser}` metadata to each feature |

### The `cucumber-html` report

`cucumber-html` writes the page Cucumber's own `html-formatter` makes: features as living documentation, with the result, errors and attachments of each step, search and tag filters. In a run of several projects each has its own copy of a feature, named `[project]:path`.

| Option | Default | Effect |
| --- | --- | --- |
| `title` | `Cucumber` | Title of the page |
| `skipAttachments` | `false` | `true` leaves attachments out; a list such as `["video/webm", "application/zip"]` leaves out those types |
| `externalAttachments` | `false` | Keep attachments in a directory beside the report (`cucumber-data` for `cucumber.html`) instead of inside it |
| `attachmentsBaseURL` | that directory | Where the report looks for them, if they are uploaded somewhere else |

The `messages` stream takes the same options for attachments.

## Environment variables

`FERRIDRIVER_DEBUG`, `RUST_LOG`, the per-reporter `FERRIDRIVER_<NAME>_OUTPUT_FILE` and every key of the configuration (`FERRIDRIVER_TEST__BDD__TAGS`) apply. See the [CLI reference](/cli/ferridriver#environment-variables).
