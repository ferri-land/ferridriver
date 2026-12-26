# ferridriver-cli

[![crates.io](https://img.shields.io/crates/v/ferridriver-cli.svg?logo=rust&color=c97b4a)](https://crates.io/crates/ferridriver-cli)
[![docs.rs](https://img.shields.io/docsrs/ferridriver-cli?logo=docs.rs&color=c97b4a)](https://docs.rs/ferridriver-cli)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-c97b4a.svg)](https://github.com/salamaashoush/ferridriver)

The `ferridriver` command-line binary. The main subcommands:

| Subcommand       | Purpose |
|------------------|---------|
| `ferridriver mcp` | Run the MCP server (stdio or HTTP transport) |
| `ferridriver test` | Run TypeScript and JavaScript specs, Gherkin features and Rust tests |
| `ferridriver run` | Execute a JavaScript / TypeScript script with Playwright-style bindings |
| `ferridriver install` | Download browser binaries into the local cache |
| `ferridriver codegen` | Record interactions in a headed browser; emit a runnable script |

### Codegen

`ferridriver codegen <url> [--output rec.ts] [--language ts\|rust\|gherkin]`
opens a headed browser, records your clicks / fills / navigation, and emits
code. The default TypeScript output is a runnable script that reuses the
live `page` when present (so the MCP `run_script` tool can replay it on an
existing session) and otherwise launches its own browser — so the same file
runs via `ferridriver run rec.ts`.

## Install

```bash
# From crates.io
cargo install ferridriver-cli

# From GitHub releases
curl -fsSL https://github.com/salamaashoush/ferridriver/releases/latest/download/ferridriver-VERSION-TARGET.tar.gz | tar xz
```

## Global flags

```
-v, --verbose...   Cumulative log level (-v debug, -vv trace incl. CDP)
-c, --config PATH  Config file (TOML / YAML / JSON; format inferred from extension).
                   Auto-searches ferridriver.toml in the current directory and
                   ~/.config/ferridriver/ when not specified.
```

## `ferridriver mcp`

```
--backend BACKEND       cdp-pipe (default) | cdp-ws | webkit | bidi
--headless              Run the browser without a visible window
--executable-path PATH  Path to a Chrome / Chromium binary
--connect URL           WebSocket URL of an already-running browser
--auto-connect[=CHANNEL] Connect to the Chrome that is running
--user-data-dir DIR     Persistent Chrome profile directory (used by --auto-connect)
--transport TRANSPORT   stdio (default) | http
--port N                HTTP port (default: 8080)
```

## `ferridriver test`

```
ferridriver test [FILES...] [-g REGEX] [--tag EXPR] [--project NAME] [-j N]
                 [--reporter SPEC]... [--watch | --ui | --debug] [BROWSER FLAGS]
                 [-- CARGO_ARGS...]
```

One run for every kind of test: specs and features that `testMatch` names, and
the Rust test targets of `[test.rust]`. Steps are in `[test.bdd] steps`. No Node
and no Bun: files are compiled with Oxc to QuickJS bytecode once and run on the
embedded engine.

## `ferridriver run`

```
ferridriver run [SCRIPT|-] [-e CODE] [--timeout MS] [-- ARGS...]
```

Executes a script with Playwright-shaped `chromium()` / `firefox()` /
`webkit()` factory globals — the script launches its own browser; no
`page` / `context` / `request` is pre-bound. `.ts` / `.tsx` files (or any
source with top-level `import` / `export`) are rolldown-bundled and run as
an ES module whose `default` export is the result; plain `.js` scripts use
the wrap-and-eval path where top-level `return <value>` is the result.
`args` is the positional list exposed as a global. `-` reads from stdin.

## `ferridriver install`

```
ferridriver install [BROWSERS]... [--with-deps]
```

Browsers: `chromium`, `chromium-headless-shell`, `firefox`, `webkit`.
Defaults to `chromium` when none specified. `--with-deps` also installs
Linux system libraries via the platform package manager (`apt-get`,
`pacman`, `dnf`, `brew`).

`ferridriver install webkit` downloads Playwright's WebKit build
(including `pw_run.sh`) into the cache. You can also point at an existing
Playwright WebKit checkout via `FERRIDRIVER_WEBKIT`, or use Playwright's
own cache (`npx playwright install webkit` once).

## Environment variables

| Variable                  | Purpose |
|---------------------------|---------|
| `RUST_LOG`                | Standard tracing env filter — takes priority. Example: `RUST_LOG=warn,ferridriver::cdp=trace`. |
| `FERRIDRIVER_DEBUG`       | Category-based filter when `RUST_LOG` is unset. Values: `*` / `all`, `cdp`, `step` / `steps`, `hook` / `hooks`, `worker`, `fixture`, `reporter`, `action`, `runner`, or any tracing target. |
| `FERRIDRIVER_PROFILE`     | `chrome` writes `trace-{pid}.json`; `console` enables the `tokio-console` dashboard. |
| `FERRIDRIVER_TRACE_FILE`  | Override the Chrome trace output path. |
| `FERRIDRIVER_BROWSERS_PATH` | Override the browser cache directory. Defaults to platform cache dir (`~/.cache/ferridriver/` on Linux, `~/Library/Caches/ferridriver/` on macOS, `%LOCALAPPDATA%/ferridriver/` on Windows). |
| `FERRIDRIVER_WEBKIT`      | Override the Playwright WebKit checkout path (containing `pw_run.sh`). |

## Configuration file

`ferridriver.toml`, `ferridriver.yaml` / `.yml`, or `ferridriver.json`.
Search order: `-c PATH` → current directory → `~/.config/ferridriver/`.
Wire keys are camelCase.

```toml
[browser]
# The browser of every command, and its instances.

[mcp]
# The MCP server.

[test]
# Test runner defaults: workers, timeouts, reporters, projects.

[scripting]
allowEnv = ["HOME", "TZ"]  # process.env keys a script may read

[extensions]
acme = "./extensions/acme.ts"
```

See `ferridriver-config` for the full schema. The `mcp` and `test`
sections are documented at <https://salamaashoush.github.io/ferridriver/>.

## License

MIT OR Apache-2.0
