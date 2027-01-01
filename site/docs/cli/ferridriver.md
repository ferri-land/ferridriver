---
title: ferridriver CLI
description: Complete command-line reference for the ferridriver subcommands, global flags, shared browser options, exit codes, and environment variables.
---

# `ferridriver`

A single static binary that drives Chromium, Firefox, WebKit, Safari, Ladybird, Lightpanda, and blood-browser behind one Playwright-shaped API. TypeScript specs, BDD step definitions, the MCP server, the trace viewer, UI mode, and the HTML report all compile into the binary and run offline with zero Node.js required.

## Synopsis

```text
ferridriver [GLOBAL FLAGS] <SUBCOMMAND> [ARGS]
```

| Subcommand | Alias | Purpose |
|------------|-------|---------|
| `ferridriver init` | — | Scaffold a new TypeScript, BDD, or Rust (`--rust`) test project |
| `ferridriver mcp` | — | Run the MCP server (stdio or HTTP) for AI agents |
| `ferridriver annotate` | — | Open a page for a person to pin elements on, or wait for the next batch (`annotate wait`) |
| `ferridriver test` | `t` | Run tests: TypeScript and JavaScript specs, Gherkin features, and Rust `#[ferritest]` functions, in one run |
| `ferridriver run` | `r` | Execute a JS / TS script with Playwright-style bindings |
| `ferridriver fetch` | `f` | Read pages: Markdown, text, links, tables, metadata, typed data, PDF, pictures |
| `ferridriver read` | — | Read the text of a file: PDF, CSV, JSON, plain text |
| `ferridriver install` | — | Download browser binaries, drivers, and companion tools into the local cache |
| `ferridriver codegen` | — | Record interactions in a browser or live session, or pick an element locator |
| `ferridriver session` | `s` | Manage and drive named long-lived browser sessions (`open`, `attach`, `list`, `close`, `close-all`) |
| `ferridriver browser` | — | Serve a launched Chromium or Firefox browser over its native protocol (`browser serve`) |
| `ferridriver config` | `cfg` | Print the resolved configuration, active layers, and per-key provenance |
| `ferridriver doctor` | — | Verify config, extensions, instance commands, and installed browsers end to end |
| `ferridriver ext` | — | Author, type-check, watch, and generate editor `.d.ts` files for extensions (`check`, `dev`, `types`) |
| `ferridriver trace` | — | Inspect recorded traces: open in the embedded viewer (`view`), print as text (`show`), or list (`ls`) |
| `ferridriver report` | — | Show the HTML report of a run (`show`), or combine those of its shards (`merge`) |
| `ferridriver upgrade` | — | Upgrade or switch channels (`--stable`, `--canary`, `--tag`) on the `ferridriver` binary |
| `ferridriver completions` | — | Generate shell completion scripts (`bash`, `zsh`, `fish`, `powershell`, `elvish`) |
| `ferridriver worker` | — | Run a long-lived worker daemon with a warm browser pool and QuickJS bytecode cache |

## Global flags

These flags are accepted before or after any subcommand:

```text
-v, --verbose...           Cumulative log level (-v debug, -vv trace including CDP/protocol frames)
-q, --quiet                Warnings, errors, and final results only — silence progress narration
    --format human|json    Output format for document-producing commands (`json` also renders errors as JSON)
    --json                 Shorthand for `--format json`
    --color auto|always|never
                           Control ANSI color (`auto` disables color on pipes, `NO_COLOR`, or coding agents)
```

### Configuration flags (per-command)

The config-reading commands (`mcp`, `test`, `run`, `fetch`, `annotate`, `codegen`, `session`, `config`, `doctor`, `ext`, `trace`, `audit`, `report`, and `worker`) also accept:

```text
-c, --config PATH          Explicit config file (TOML/YAML/JSON/TS) layered on top of discovered config
    --no-inherit           Ignore machine-, user-, and repository-level config layers
                           (also settable via `FERRIDRIVER_NO_INHERIT=1`)
```

:::info Utility commands skip config loading
`init`, `install`, `browser`, `upgrade`, and `completions` do not read configuration files and intentionally do not accept `-c`/`--config` or `--no-inherit`.
:::

## Browser flags

One set for every command that opens a browser: `test`, `mcp`, `codegen`, `session open` and `config`. They win over `[browser]` and `[test.use]` in the configuration.

```text
--browser NAME             chromium | firefox | webkit | safari | ladybird | lightpanda | blood-browser
--backend BACKEND          cdp (cdp-pipe, cdp-ws) | juggler | bidi | webkit | webdriver
--cdp-transport TYPE       pipe (default) | ws (applies to CDP backends)
--headless / --headed      Without a window, or in one
--channel CHANNEL          A distribution of the browser: chrome, msedge, chrome-beta, ...
--executable-path PATH     The browser's binary
--connect URL              Connect to a browser that is already there, or a WebDriver endpoint
--auto-connect[=CHANNEL]   Connect to the Chrome that is running (`chrome` unless named)
--user-data-dir DIR        Profile directory to start with, or where `--auto-connect` looks
```

`run`, `codegen`, `annotate`, `audit` and `annotate wait` take `-s, --session NAME` for a [named session](/scripting/named-sessions), and `--context NAME` for one of its contexts where that makes sense. Every time is in milliseconds.

## `ferridriver init`

```text
ferridriver init [DIR] [--rust | [--ts] [--bdd]] [--agents [claude|cursor|codex|all]]
                 [--config-format toml|yaml|json] [--force]
```

Scaffolds a ready-to-run project in `DIR` (defaults to the current directory):

- **`--rust`**: writes `tests/e2e.rs` (`#[ferritest]` + `ferridriver_test::main!()`) and `ferridriver.toml`, and prints the `Cargo.toml` snippet. Auto-selected when `Cargo.toml` is present unless `--ts` or `--bdd` is passed; conflicts with `--ts` and `--bdd`.
- **`--ts`**: writes `ferridriver.toml`, `tests/example.spec.ts`, `tests/tsconfig.json`, and bundled `@ferridriver/*` `.d.ts` declarations (default when no `Cargo.toml` is present). Can be combined with `--bdd`.
- **`--bdd`**: scaffolds `tests/features/example.feature` and `tests/steps/example.ts` along with `ferridriver.toml`, `tests/example.spec.ts`, `tests/tsconfig.json`, and bundled `@ferridriver/*` types. Can be combined with `--ts`.
- **`--agents [TARGETS]`**: scaffolds Planner, Generator, and Healer agent definitions wired to Ferridriver's MCP workflow (`snapshot(interactive_only=true)`, `run_script(code_language="ts")`, offline `diagnostics(type="trace_inspect")`, and `ferridriver test`). Accepts `claude` (`.claude/agents/ferridriver-{planner,generator,healer}.md`), `cursor` (`.cursor/rules/ferridriver-agents.mdc`), `codex` (`AGENTS.ferridriver.md`), `all`, or a comma-separated list (for example `--agents claude,cursor`). Passing bare `--agents` defaults to `all`. Existing files are never overwritten unless `--force` is passed.
- **`--force`**: overwrite existing files instead of skipping them.

## `ferridriver mcp`

```text
ferridriver mcp [CONFIG FLAGS] [BROWSER FLAGS]
                [--transport stdio|http] [--host ADDR] [--port N]
                [--token TOKEN]... [--exit-with-stdin]
                [--annotate | --no-annotate | --annotate-mode disabled|local|remote|hybrid]
                [--annotate-token TOKEN] [--files-dir DIR]
```

Starts the Model Context Protocol server with 13 tools for coding agents. Binding a non-loopback `--host` requires at least one `--token` (or comma-separated `FERRIDRIVER_MCP_TOKEN`); each distinct token receives its own isolated set of browsers. `--exit-with-stdin` tears down the HTTP server and its browsers when stdin closes. `--files-dir` [keeps what the browser downloads](/mcp/setup#keeping-files) and adds two tools for it.

See [MCP overview](/mcp/overview) and [Client setup](/mcp/setup).

## `ferridriver annotate`

```text
ferridriver annotate [URL] [--browser NAME] [--channel CHANNEL] [--prompt TEXT] [-o, --output DIR]
                     [--mcp-port N] [--auto-connect[=CHANNEL] | -s, --session NAME | --connect URL]
ferridriver annotate wait [-s, --session NAME] [--after N] [--timeout MS] [--json]
                          [--mcp-url URL [--token TOKEN]]
```

Opens a browser window with the annotation dock, Chromium unless `--browser` or the config file names another. `--mcp-port` needs Chromium. `annotate wait` blocks until the next batch, prints it, and exits; each run returns the next batch no earlier run has returned. See [Visual annotations](/mcp/annotations).

## `ferridriver test`

```text
ferridriver test [FILES...] [FLAGS] [CONFIG FLAGS] [BROWSER FLAGS] [-- CARGO_ARGS...]
```

Runs every test there is, whatever it is written in, with one set of workers, reporters and exit status:

| Tests | Where they are found |
|-------|----------------------|
| TypeScript and JavaScript specs | `testMatch`, by default `**/*.{spec,test}.{ts,js,...}` |
| Gherkin features | `testMatch`, by default `**/*.feature` |
| Rust `#[ferritest]` functions and `bdd_main!` features | The test targets of `[test.rust]`, which Cargo builds |

```bash
ferridriver test                               # everything the config names
ferridriver test tests/login.spec.ts           # one file
ferridriver test tests/checkout.feature:14     # the scenario on that line
ferridriver test tests/e2e.rs --tag @smoke     # tests in Rust: builds and runs that target
ferridriver test --ui                          # all of them in the browser
```

`FILES` narrow the run to paths, globs or parts of a path. A file that exists runs also where `testMatch` does not name it.

**Selection**

```text
-g, --grep REGEX           Only tests whose title matches
-G, --grep-invert REGEX    Leave out those
    --tag EXPR             Only tests with these tags: `@smoke`, or `@smoke and not @wip`
    --project NAME         Only this `[test.projects]` entry, and what it depends on (repeatable)
    --last-failed          Only what failed in the last run
    --only-changed [REF]   Only files with changes since REF (`HEAD`), or that import some
    --test-id ID           Only the test with this stable id from `--list --format json` (repeatable)
    --test-list FILE       A file of such ids, one per line
    --shard X/N            One part of N
    --shard-assignment FILE
                           JSON map of stable ids to shards (requires `--shard`)
    --pass-with-no-tests   Succeed when nothing is selected, which otherwise fails
```

**Instead of a run**

```text
    --list                 List the tests, and the steps of features that match no definition
    --list-steps           List every step definition, with where it is
    --dry-run              Match the steps of every feature without running them
```

**Run**

```text
-j, --workers N            How many at once, or a share of the CPU: `4`, `50%`
    --fully-parallel       Run the tests of one file in parallel too
    --retries N            Try a test that fails again
    --timeout MS           What one test may take
-x                         Stop at the first failure
    --max-failures N       Stop after N
    --repeat-each N        Run each test N times
    --shuffle [SEED]       Run in random order
    --forbid-only          Fail if a test is marked `only`
-p, --profile NAME         Use `[test.profiles.NAME]`
    --steps GLOB           Files with step definitions, instead of `[test.bdd] steps` (repeatable)
    --module-alias SPECIFIER=MODULE
                           Answer an import with a built-in module
```

**Work on tests**

```text
    --watch                Run again when files change
    --ui [--ui-port PORT]  Run, watch and debug in a page on localhost
    --debug [start|fail]   Stop a test and publish its browser as a session
-u, --update-snapshots [MODE]
                           Write snapshots: `all`, `changed` (a bare `-u`), `missing`, `none`
    --update-source-method METHOD
                           For snapshots in the source: `patch` (default), `3way`, `overwrite`
    --ignore-snapshots     Do not compare them
```

**Output**

```text
    --reporter NAME[=FILE] In place of the configured reporters (repeatable)
    --add-reporter NAME    Beside them (repeatable)
    --output DIR           Where what tests leave behind goes
    --trace MODE           off | on | retain-on-failure | on-first-retry | on-all-retries | ...
    --video MODE           The same modes
```

What stands after `--` goes to Cargo: `ferridriver test tests/e2e.rs -- --locked`. How features run (`strict`, `language`, `stepTimeout`, `worldParameters`, ...) is said in [`[test.bdd]`](/test-runner/config#feature-files), and for one run in the environment: `FERRIDRIVER_TEST__BDD__STRICT=false ferridriver test`.

## `ferridriver run`

```text
ferridriver run [SCRIPT|-] [-e, --eval CODE] [--instance NAME [--headed] [--fresh]]
                [-s, --session ID [--context CTX]] [--extension SPEC]...
                [--timeout MS] [--trace]
                [--code [ts|rust|gherkin]] [--code-out FILE] [--as-test] [--report]
                [CONFIG FLAGS] [-- ARGS...]
```

Executes a TypeScript or JavaScript script with Playwright-style globals (`chromium`, `firefox`, `webkit`, `safari`, `ladybird`, `lightpanda`, `bloodBrowser`, `request`, `fs`, `commands`). Passing `--session` binds `page`, `context`, and `request` (not `browser`); passing `--instance` binds `browser` as well. Pass `-` to read from stdin or `-e`/`--eval` for inline source. Positional arguments after `--` are exposed as `args`.

- `--code` / `--code-out` / `--as-test` echo every executed action as runnable TypeScript, a `@ferridriver/test` spec, a Rust `#[ferritest]`, or a Gherkin `.feature` file.
- `--report` prints agent-facing Markdown sections (result, emitted code, and live page state for `--session` runs).

## `ferridriver fetch`

```text
ferridriver fetch [URL]... [--urls-file FILE|-]
                  [--as OUTPUT,...] [--extract SPEC [--next SELECTOR] [--pages N]]
                  [--main] [--selector SELECTOR] [--links inline|reference|none] [--no-images]
                  [--collapsed] [--max-chars N] [--prefer-markdown] [--single-page] [--full-page]
                  [-o, --output PATH | --resume FILE]
                  [--wait-until settled|load|domcontentloaded|networkidle] [--wait-for SELECTOR]
                  [--scroll[=SCREENS]] [--consent keep|reject|accept] [--timeout MS] [--load-all] [--no-js]
                  [-j, --concurrency N] [--per-host N] [--delay MS] [--retries N] [--ignore-robots]
                  [-H, --header HEADER]... [-A, --user-agent TEXT] [--proxy URL] [--ca-cert PATH]...
                  [--storage-state PATH] [BROWSER FLAGS] [--instance NAME | -s, --session ID] [CONFIG FLAGS]
```

Reads pages as a person sees them. What the outputs hold, and the spec of `--extract`, is in [Data tools](../api/data-tools.md).

```bash
ferridriver fetch example.com/post --main                     # Markdown on standard output
ferridriver fetch example.com --as markdown,links,metadata    # one line of JSON, one visit
ferridriver fetch example.com --as pdf --single-page -o page.pdf
ferridriver fetch shop.example.com --next 'a[rel=next]' \
  --extract '{"items": [{"selector": ".card", "fields": {"name": "h3", "url": "a@href"}}]}'
ferridriver fetch --urls-file urls.txt --main --resume pages.jsonl
```

`--as` takes `markdown` (the default), `text`, `html`, `links`, `images`, `tables`, `csv`, `metadata`, `forms`, `aria`, `pdf` and `screenshot`.

**Output.** One output of one page is written as it is. Anything more, or `--json`, is a line of JSON for each page as soon as it is read: `url`, `finalUrl`, `status`, `title`, `ms`, `error` (`null`, or a `kind` and a `message`), and each output under its name, `data` for what `--extract` found, PDF and pictures in base64. With `-o` and more than one output or page, each goes to a file of its own in that directory, and the line names them. `--resume` appends the lines to a file and leaves out the pages it already has. The exit status is 1 when a page failed, which does not stop the others.

When a coding agent runs the command, text on standard output comes between `<untrusted-page-content>` marks. Redirected to a file it does not.

**Loading.** A page is read once it has loaded, its requests for data are answered, and it no longer changes (`--wait-until settled`, 5 seconds at most). For what a timer brings later, name it with `--wait-for`. `--scroll` goes to its end first, for what loads on the way. `--consent` presses a button of a cookie banner; `--main` leaves such banners out without touching them. When only text is asked for, images, media and fonts are not loaded, nor are the hosts of the usual trackers in Chromium. Images are still named with their addresses. `--load-all` loads everything.

**Many pages.** One browser reads all of them, 8 at a time or as many as there are cores, 4 of one host. robots.txt is respected, as is its `Crawl-delay`, for the name `ferridriver` or else for `*`; `--ignore-robots` reads all the same. A host that answers 429 or 503 is asked again after its `Retry-After`. `--delay` sets the least time between two pages of a host.

**Browsers.** All of them read text. [PDF](../api/data-tools.md#pdf) needs one that prints. `--session` reads in a tab of a live session, with its cookies. The proxy, the viewport and the user agent of the config's `[browser]` hold here as elsewhere; `--ca-cert` trusts an authority of your own.

## `ferridriver read`

```text
ferridriver read [--as pdf|csv|json|text] [--from N] [--offset N] [--max-chars N]
                 [--overlap N] [--max-memory MIB] [--max-seconds SECONDS] [--json] FILE
```

Prints the text of a file, or a part of it with where the next one starts. What each kind gives is in [Data tools](../api/data-tools.md#files).

```bash
ferridriver read invoice.pdf                        # page by page, under "--- page 1 of 3 ---"
ferridriver read orders.csv --from 2001             # the header, then the rows from there
ferridriver read big.log --offset 32000 --json      # {"kind", "bytes", "text", "next"}
```

A file made to exhaust its reader ends the command at `--max-memory` (512 MiB) or `--max-seconds` (20), with the exit status of an aborted process. A file that cannot be read, or has nothing at that place, gives a message and exit status 1.

## `ferridriver install`

```text
ferridriver install [TARGETS...] [--with-deps] [--no-remove]
                    [--accept-licenses] [--android-api-level N] [--android-sdk DIR]
```

Downloads browser binaries, drivers, and companion tools into the local cache. Defaults to `chromium` when no target is given.

Supported targets (15 total):

| Category | Targets |
|----------|---------|
| Desktop browsers | `chromium`, `chromium-headless-shell`, `firefox`, `webkit`, `safari`, `ladybird`, `lightpanda`, `blood-browser` |
| WebDriver | `chromedriver` (matched to installed Chromium for classic WebDriver) |
| Mobile | `android` (SDK/emulator components), `android-driver` (UI Automator APKs for `AndroidDevice`), `ios` (iOS Simulator tooling) |
| Companion tools | `axe` (axe-core bundle for accessibility audits), `ffmpeg` (video encoder for Firefox, WebKit, and Chromium screencast capture) |

- `--with-deps`: installs required Linux system libraries via the platform package manager.
- `--no-remove`: retains older cached builds instead of pruning superseded versions.
- `--accept-licenses`, `--android-api-level` (default `35`), `--android-sdk`: options for Android SDK installation.

## `ferridriver codegen`

```text
ferridriver codegen [URL] [-o, --output FILE] [--language ts|rust|gherkin]
                    [--target script|test|plain] [--title TITLE]
                    [-s, --session NAME [--context CTX]]
                    [--pick-locator] [BROWSER FLAGS]
```

Opens a browser window (or records on a live named session with `--session`), records clicks, fills, selects, and navigations as Playwright-style locators, and writes code to `--output` or stdout. The browser is the one of `[browser]`, or what the flags say.

- `--language`: `ts` (default), `rust` (`#[ferritest]`), or `gherkin` (`.feature`).
- `--target` (for `ts`): `script` (runnable via `ferridriver run` or MCP `run_script`), `test` (`@ferridriver/test` spec; `--title` sets the test title in `--session` mode), or `plain` (bare steps for `[test] scriptMatch` files).
- `--pick-locator`: opens the page, waits for a click, and prints the generated Playwright-style selector for that element (incompatible with `--session`).
- Interactive terminal commands (in `--session` mode): type `visible`, `text`, or `value` + Enter then click an element to record an assertion; `url` / `title` assert the page; `pause` / `record` toggle recording; `stop` or Ctrl+C finishes.

## `ferridriver session`

```text
ferridriver session open ID [URL] [--instance NAME] [--extension SPEC]...
                         [--host ADDR] [--port N] [--exit-with-stdin] [BROWSER FLAGS]
ferridriver session attach ID
ferridriver session list                  # alias: ls
ferridriver session close ID
ferridriver session close-all
```

Hosts a persistent browser in the background under a named session ID so repeated `ferridriver run --session <id>` or `ferridriver codegen --session <id>` calls reuse the same live pages, cookies, and `vars`. Pass `--host` / `--port` to serve over TCP (non-loopback endpoints require a token from `FERRIDRIVER_SESSION_TOKEN` or an auto-generated token). See [Named sessions](/scripting/named-sessions).

## `ferridriver browser`

```text
ferridriver browser serve [--browser chromium|firefox] [--host ADDR] [--port N]
                          [--token TOKEN] [--ws-path PATH] [--headed]
                          [--allowed-origin ORIGIN]... [--allowed-host HOST]...
                          [--executable-path PATH] [--arg SWITCH]...
                          [--proxy URL] [--proxy-bypass HOSTS] [--exit-with-stdin]
```

Launches a browser and serves its native protocol (Chromium DevTools Protocol or Firefox WebDriver BiDi) to remote clients, printing the WebSocket URL on stdout. Clients connect via `ferridriver test --connect`, `chromium().connectOverCDP()`, or `firefox().connect()`.

No web page can connect, whatever it knows, because a browser lets every site it shows dial a port of the machine. Name the origin of your own with `--allowed-origin`. A client without a token has to dial an address, `localhost`, or a name given with `--allowed-host`, so that no site can point a name of its own here.

Binding a non-loopback `--host` enforces token authentication (`--token` or `FERRIDRIVER_BROWSER_TOKEN`, auto-generated if omitted). `--proxy` (or `FERRIDRIVER_BROWSER_PROXY`) routes all browser traffic through an HTTP or SOCKS5 proxy while keeping proxy credentials out of client processes.

## `ferridriver config`

```text
ferridriver config [--resolved] [CONFIG FLAGS] [BROWSER FLAGS]
```

Inspects the resolved configuration stack across machine, user, repository, cwd, `--config`, environment overrides, and CLI flags, showing which layer supplied each key. Pass `--resolved` to print only the merged configuration document (combine with `--json` for scripts).

## `ferridriver doctor`

```text
ferridriver doctor [--instances] [CONFIG FLAGS]
```

Runs end-to-end environment diagnostics: locates config files, verifies installed browsers, tells the version, level and lacks of each configured browser, loads configured extensions, and checks runtime prerequisites. Pass `--instances` to also execute each configured instance's args/discover commands.

## `ferridriver ext`

```text
ferridriver ext check [PATHS...] [-w, --watch] [--no-typecheck] [--inherit-compiler-options]
ferridriver ext dev   [PATHS...] [--no-typecheck] [--inherit-compiler-options]
ferridriver ext types [-o, --out DIR]
```

- `check`: resolves, type-checks, and loads extensions, reporting registered tools, capabilities, and unmet requirements (exits non-zero on error, suitable for CI).
- `dev`: runs `check` continuously on file save.
- `types`: extracts `@ferridriver/extension` and `@ferridriver/test` `.d.ts` files directly from the binary (defaults to `./node_modules`) so editors get full autocomplete without `npm install`.

## `ferridriver trace`

```text
ferridriver trace view [TRACE] [--port N] [--host ADDR] [--no-open]
ferridriver trace show [TRACE] [--errors] [--limit N] [--hide logs|console|network]...
ferridriver trace ls   [DIR]
```

- `view`: serves the embedded Playwright trace viewer offline and opens `TRACE` (a `trace.zip`, an interrupted trace directory, or an `http(s)` URL; defaults to the newest trace in `outputDir`).
- `show`: prints the trace call tree, timings, errors, console messages, and network requests in the terminal (combine with `--json` for structured output).
- `ls`: lists recorded traces newest-first.

## `ferridriver report`

```text
ferridriver report show  [REPORT] [--host ADDR] [--port N] [--no-open]
ferridriver report merge [INPUTS...] [--reporter NAME[=FILE]]... [-o, --output DIR]
```

- `show`: serves an HTML report, its directory or a `.zip` of it. Without `REPORT`, the one written last.
- `merge`: replays every `blob` archive (`report-*.zip`) and `stream` `.jsonl` file under `INPUTS` through the reporters, for the report that a run without shards would have written. Exits non-zero if a test of the merged run failed.

```bash
ferridriver test --reporter blob --shard 1/4
ferridriver report merge blobs/ --reporter html --reporter junit=test-results/junit.xml
```

## `ferridriver upgrade`

```text
ferridriver upgrade [--check] [--canary | --stable] [--tag TAG] [--force]
```

Downloads and replaces the running `ferridriver` binary in place from GitHub Releases. Use `--check` to inspect available updates without modifying disk, `--canary` to track builds from `main`, `--stable` to return to tagged releases, or `--tag v0.9.0` to pin a specific version.

## `ferridriver completions`

```text
ferridriver completions [bash|elvish|fish|powershell|zsh]
```

Prints a completion script to stdout (detects the shell from `$SHELL` when omitted):

```bash
ferridriver completions zsh > ~/.zfunc/_ferridriver
ferridriver completions bash >> ~/.bashrc
ferridriver completions fish > ~/.config/fish/completions/ferridriver.fish
```

## `ferridriver worker`

```text
ferridriver worker [--stdio | --listen ADDR] [--token SECRET]
                   [--max-browsers N] [--max-runs N] [--max-rss-mb MB]
                   [--idle-timeout MS] [--exit-with-stdin]
                   [CONFIG FLAGS]
```

Runs a long-lived worker daemon that keeps pre-warmed browser processes keyed by launch fingerprint alongside a content-addressed QuickJS bytecode cache. Each job executes in a fresh ephemeral `BrowserContext` that is unconditionally closed on completion (recycling the parent browser on close timeout, crash, run-count cap, RSS ceiling, or idle TTL).

Speaks UTF-8 JSON frames delimited by a single NUL (`\x00`) byte (up to 64 MiB per frame) over `--stdio` (default) or `--listen <host:port | unix:///path>`. Binding a non-loopback `--listen` address requires `--token` (or `FERRIDRIVER_WORKER_TOKEN`), presented via an initial `worker.auth` command.

Supported verbs: `worker.ping`, `worker.stats`, `worker.run_script`, `worker.audit`, `worker.heap_check`, `worker.recycle`, and `worker.shutdown`.

## Exit status of `test`

| Status | Meaning |
|--------|---------|
| `0` | Every test passed (flaky tests count as passed unless `failOnFlakyTests` is enabled). |
| `1` | At least one test failed. |
| `2` | Usage or configuration error; nothing ran. |
| `3` | Interrupted by SIGINT or SIGTERM. In-flight tests finish and report; a second signal exits immediately. |
| `4` | Infrastructure failure: browser failed to launch, worker crashed, or web server failed to start. |

See [Reporters](/test-runner/reporters) for the full reporter catalog and configuration options.

## Environment variables

| Variable | Purpose |
|----------|---------|
| `FERRIDRIVER_<SECTION>__<KEY>` | Any key of the configuration, `__` between levels and `_` between words: `FERRIDRIVER_TEST__WORKERS=2`, `FERRIDRIVER_TEST__USE__BASE_URL=...`, `FERRIDRIVER_BROWSER__HEADLESS=true`. |
| `RUST_LOG` | Standard tracing filter (highest priority), e.g. `RUST_LOG=warn,ferridriver::cdp=trace`. |
| `FERRIDRIVER_DEBUG` | Category filter when `RUST_LOG` is unset (`*`/`all`, `cdp`, `napi`, `step`/`steps`, `hook`/`hooks`, `worker`, `fixture`, `reporter`, `action`, `runner`, or arbitrary Rust tracing target names). |
| `FERRIDRIVER_NO_INHERIT` | Set to `1` to disable config layer inheritance (equivalent to `--no-inherit`, propagates to child processes). |
| `FERRIDRIVER_PROFILE` | `chrome` writes `trace-{pid}.json` (requires building `ferridriver-cli` with `--features profiling`). |
| `FERRIDRIVER_TRACE_FILE` | Override Chrome trace output path. |
| `FERRIDRIVER_BROWSERS_PATH` | Override the browser binary cache directory. |
| `FERRIDRIVER_WEBKIT` | Override the Playwright WebKit binary path. |
| `FERRIDRIVER_MCP_TOKEN` | Comma-separated bearer tokens for `ferridriver mcp --transport http`. |
| `FERRIDRIVER_ANNOTATE_TOKEN` | Bearer token for the `/annotate/*` endpoints of `ferridriver mcp --annotate-mode remote`. |
| `FERRIDRIVER_BROWSER_TOKEN` | Bearer token for `ferridriver browser serve`. |
| `FERRIDRIVER_BROWSER_PROXY` | Upstream proxy URL (with optional credentials) for `ferridriver browser serve`. |
| `FERRIDRIVER_SESSION_TOKEN` | Bearer token for TCP `ferridriver session open --host ...`. |
| `FERRIDRIVER_WORKER_TOKEN` | Shared secret for `ferridriver worker --listen ...`. |
| `CHROMIUM_PATH` | Path to the Chromium executable. |
| `CHROMIUM_HEADLESS_SHELL_PATH` | Path to the headless shell that a launch without a window takes. |
| `FERRIDRIVER_FIREFOX` | Override the Playwright Firefox binary path. |
| `FIREFOX_PATH` | Path to Mozilla's Firefox, channel `moz-firefox`. |
| `LADYBIRD_PATH` | Path to the Ladybird executable (its `WebDriver` binary must sit beside it). |
| `LIGHTPANDA_PATH` | Path to the Lightpanda executable. |
| `BLOOD_BROWSER_PATH` | Path to the blood-browser executable. |
| `FERRIDRIVER_INSTALL_DIR` | Target directory for `install.sh`. |

## Install the binary

```bash
# Prebuilt binary (recommended)
curl -fsSL https://raw.githubusercontent.com/ferri-land/ferridriver/main/install.sh | bash

# Or build from crates.io (Rust 1.101+)
cargo install ferridriver-cli --locked
```
