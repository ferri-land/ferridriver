---
title: MCP Tools Reference
description: Complete reference for all Ferridriver MCP tools covering navigation, page snapshots, diagnostics, files, run_script, run_bdd, WebMCP, and extension hot-reload.
---

# Tools Reference

Ferridriver's MCP server exposes **thirteen tools**, and two more when it [keeps files](#files-2). Use `run_script` as your primary action path — a sandboxed QuickJS runtime with live `page`, `context`, `request`, and `browser` bindings — and rely on the remaining tools for fast observation, diagnostics, BDD runs, WebMCP, and extension management.

All browser-backed tools accept an optional `session` parameter (default: `"default"`). Sessions isolate cookies, storage, and network state using the `instance:context` format:

```text title="sessions"
session: "admin"          isolated context "admin" on the default browser instance
session: "staging:qa"     context "qa" on browser instance "staging"
session: "staging"        the same session as "staging:default", if an instance has that name
```

A session opens with `navigate`, `connect`, `page(action="new")`, or a `run_script` that names it. Any other call on a session that has no page, while others do, is refused with a list of the open sessions and their URLs, so a mistyped or forgotten name never opens a window. With more than one session open, replies name the others.

## Recommended workflow

1. Call `navigate` (or `connect`) to open or attach to a session.
2. Call `snapshot` to read the page and get a `[ref=eN]` for everything that can be acted on.
3. Act with `run_script` so multi-step interactions execute atomically in a single LLM turn.
4. Call `snapshot` or `diagnostics` to verify the resulting state.

## Session & navigation (3)

### `connect`

Attach to a running Chrome or Chromium instance via a debugger URL or automatic `DevToolsActivePort` discovery, or launch the session's browser with another engine, mode or page size. The reply tells the browser's [level and what it lacks](/concepts/backends#what-a-browser-can-do), and so does `page` with `action: "instances"`.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `url` | `string` | — | WebSocket (`ws://...`) or HTTP (`http://...`) debugger URL. Omitting `url` requires setting `auto_discover: true`. |
| `auto_discover` | `boolean` | `false` | Auto-discover a running Chrome instance from `DevToolsActivePort`. Required when `url` is omitted; ignored if `url` is set. |
| `channel` | `string` | `"stable"` | Chrome channel for auto-discovery: `stable`, `beta`, `canary`, or `chromium`. |
| `user_data_dir` | `string` | — | Custom Chrome user data directory for auto-discovery. |
| `browser` | `string` | — | Engine to launch or switch to: `chromium`, `firefox`, `webkit`, `safari`, `ladybird`, `lightpanda` or `blood-browser`. Without `headless`, Safari opens a window, its only mode. |
| `headless` | `boolean` | — | Launch with or without a window. |
| `open_url` | `string` | — | Web page to open afterwards. |
| `viewport` | `string` | — | Page size: `"1440x900"`, `"phone"`, `"tablet"`, `"laptop"`, `"desktop"`, `"window"` or `"maximized"`. See [Page size](/mcp/setup#page-size). |
| `device` | `string` | — | Playwright device to emulate, such as `"iPhone 15"`. |
| `session` | `string` | `"default"` | Target `instance:context` session key. |

### `navigate`

Navigate the active tab to a URL and return a [view of the page](#the-view-of-a-page). When the main frame registers [WebMCP](/scripting/webmcp) tools, the reply appends a `### WebMCP tools` section automatically.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `url` | `string` | required | Target URL to load. |
| `wait_until` | `string` | `"commit"` | Lifecycle wait: `commit`, `load`, `domcontentloaded`, `networkidle`, or `none`. |
| `session` | `string` | `"default"` | Target `instance:context` session key. |

### `page`

Manage tabs, history, contexts, and browser instances. Popups and `target="_blank"` tabs appear under `### Open tabs` in subsequent replies and stay unselected until you switch with `select`.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `action` | `string` | required | One of: `back`, `forward`, `reload`, `new`, `close`, `select`, `list`, `instances`, `resize`, `close_context`, `close_instance`, `close_browser`. |
| `url` | `string` | — | URL to open when `action` is `"new"`. |
| `page_index` | `integer` | — | Zero-based tab index for `select` or `close`. |
| `new_window` | `boolean` | `false` | For `new`: open a window of its own, sharing the session's login, rather than a tab. |
| `viewport` | `string` | — | For `new` and `resize`. Page size: `"1440x900"`, `"phone"`, `"tablet"`, `"laptop"`, `"desktop"`, `"window"` or `"maximized"`. See [Page size](/mcp/setup#page-size). |
| `device` | `string` | — | For `new` and `resize`. Playwright device to emulate, such as `"iPhone 15"`. |
| `session` | `string` | `"default"` | Target `instance:context` session key. |

## Observation (4)

### `snapshot`

Read the page. `format: "aria"` (default) is [the view of a page](#the-view-of-a-page): every text a person can see and everything they can act on, in all frames. `format: "markdown"` is for reading prose, and `format: "structured"` returns JSON: sections of the page, or typed data by a spec. Call it before acting.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `selector` | `string` | — | Only the element this finds: a selector (`"main"`, `"#checkout-form"`) or a ref (`"aria-ref=e12"`). Returns an error if nothing matches, or if more than one does. |
| `interactive_only` | `boolean` | `false` | For `aria`: only what can be acted on and the headings, landmarks and rows it is in. Says how many lines of text it left out. |
| `track` | `string` | — | For `aria`: a name to keep this view under. The next call with it answers only what changed, or that nothing did. |
| `depth` | `integer` | unlimited | For `aria`: levels of lines below the first. What is deeper is counted. |
| `max_chars` | `integer` | `32000` | Characters to return at most. What does not fit is counted, with the call that gets it. |
| `offset` | `integer` | `0` | For `aria`: start at this character of the view, as a view that was cut tells. |
| `end` | `integer` | — | For `aria`: end before this character of the view, as a view that was cut tells. |
| `format` | `string` | `"aria"` | `"aria"`, `"markdown"` or `"structured"`. The last two read what a person can see, as the [data tools](../api/data-tools.md) do, and always come marked as the page's words. |
| `main` | `boolean` | `false` | For `markdown` and `structured`: only what the page is about, without menus, footers, banners and comments. |
| `include` | `string[]` | `metadata`, `tables`, `markdown` | For `structured`: of `markdown`, `text`, `links`, `images`, `tables`, `metadata`, `forms` and `aria`. |
| `extract` | `object` | — | For `structured`: typed data instead, by a selector for each field or by a JSON Schema. See [typed data](../api/data-tools.md#typed-data). |
| `session` | `string` | `"default"` | Target `instance:context` session key. |

### `screenshot`

Capture a PNG, JPEG, or WebP base64 image. Use it for layout, and for what a snapshot says has no text: canvas, video, images and icons. With `marks` each thing in the window that can be acted on is framed and named by its ref, so that what you see can be clicked.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `format` | `string` | `"png"` | Image encoding: `png`, `jpeg`, or `webp`. |
| `quality` | `integer` | `80` | Compression quality (`0`–`100`) for `jpeg` and `webp` page screenshots; ignored for `png` or when `selector` is set. |
| `full_page` | `boolean` | `false` | Capture the full scrollable page instead of the viewport. |
| `selector` | `string` | — | Only the element this finds: a selector or a ref (`"aria-ref=e12"`). |
| `marks` | `boolean` | `false` | Frame what can be acted on in the window and name it by its ref. Not with `full_page`. |
| `timeout` | `integer` | `30000` | Milliseconds to wait for `selector` before failing. Lower this when probing optional elements. |
| `session` | `string` | `"default"` | Target `instance:context` session key. |

### `evaluate`

Run a single JavaScript expression inside the page context and return its JSON-serialized value. Use for quick reads; use `run_script` for multi-step flows. The answer is cut at 32,000 characters.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `expression` | `string` | required | JavaScript expression to evaluate in the active document. |
| `session` | `string` | `"default"` | Target `instance:context` session key. |

### `search_page`

Fast, token-cheap grep across page content (literal or regex) with surrounding text context.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `pattern` | `string` | required | Text or regular expression to search for. |
| `regex` | `boolean` | `false` | Interpret `pattern` as a regular expression. |
| `case_sensitive` | `boolean` | `false` | Enable case-sensitive matching. |
| `context_chars` | `integer` | `150` | Characters of surrounding context per match. |
| `selector` | `string` | — | Only the element this finds: a selector or a ref (`"aria-ref=e12"`). |
| `max_results` | `integer` | `25` | Maximum number of matches to return. |
| `session` | `string` | `"default"` | Target `instance:context` session key. |

## Diagnostics (1)

### `diagnostics`

Inspect console logs, network requests, performance traces, audits, heap snapshots, code coverage, or offline recorded `.zip` trace archives.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `type` | `string` | required | One of: `console`, `console_detail`, `network`, `network_detail`, `trace_start`, `trace_stop`, `trace_insight`, `trace_inspect`, `audit`, `accessibility`, `page_quality`, `heap_summary`, `heap_baseline`, `heap_diff`, `heap_query`, `coverage_start`, `coverage_stop`. |
| `level` | `string` | `"all"` | Console severity filter: `log`, `warn`, `error`, `info`, `debug`, or `all`. |
| `limit` | `integer` | varies | Maximum entries to return (defaults to `50` for logs, `30` for `trace_inspect` and waterfall, `20` for coverage, `10` for heap, `5` for reports). |
| `filter` | `string` | — | Case-insensitive substring match applied before `limit` (matches request URL for `network`, message text for `console`, or action/error/network text for `trace_inspect`). |
| `summary` | `boolean` | `false` | For `network`: return compact `{ id, method, status, resourceType, url, failure }` objects instead of full records with all request and response headers. |
| `trace_path` | `string` | — | For `trace_inspect`: path to a recorded `trace.zip` archive (or loose trace directory) inspected completely offline without launching a browser. Under `--sandbox strict`, paths are confined to `artifacts_root` and `script_root`. |
| `errors_only` | `boolean` | `false` | For `trace_inspect`: include only failed actions alongside trace errors, failing network requests (4xx/5xx/network errors), console errors, and deterministic `heal_candidates`. |
| `format` | `string` | `"markdown"` | Output format (`"markdown"` or `"json"`). `trace_inspect` responses are capped at an 8 KiB token budget in both formats. |
| `session` | `string` | `"default"` | Target `instance:context` session key (unused by offline `trace_inspect`). |

:::tip Offline CI trace debugging with `trace_inspect`
Call `diagnostics(type="trace_inspect", trace_path="test-results/.../trace.zip", errors_only=true)` to inspect a recorded trace without starting a browser. When a failed interaction recorded a `locatorBundle` and page fingerprints, `trace_inspect` includes ranked Playwright `heal_candidates` (`getByTestId`, `getByRole`, `getByLabel`) while never suggesting edits to `expect(...)` assertions.
:::

:::tip Keep network payloads small
Full network records include every request and response header and can reach hundreds of kilobytes on complex pages. Pass `summary: true` (and `filter` when targeting an API prefix) unless you specifically need headers.
:::

## Scripting (1)

### `run_script`

Execute JavaScript or TypeScript in the server's embedded QuickJS runtime against live `page`, `context`, `request`, `browser`, `expect`, `vars`, `fs`, `artifacts`, `commands`, `tools`, and WHATWG `fetch` globals.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `source` | `string` | — | Inline JavaScript wrapped in an async IIFE (`return <value>` sets the result). Mutually exclusive with `path`. |
| `path` | `string` | — | Path to a script file (`.js`, `.mjs`, `.ts`, `.tsx`, `.mts`, `.cts`). Relative paths resolve against `script_root`. In `standard` sandbox mode, absolute paths are also accepted; under `--sandbox strict`, paths outside `script_root`, `..` components, and symlinks escaping `script_root` are rejected. Mutually exclusive with `source`. |
| `args` | `array` | `[]` | Positional arguments bound to the `args` global (never interpolated into `source`). |
| `timeout_ms` | `integer` | `300000` | Per-call wall-clock timeout in milliseconds (capped by server maximum). |
| `memory_limit_mb` | `integer` | `256` | Per-call QuickJS memory quota in MiB. |
| `code_language` | `string` | — | Optionally emit reproducing code lines in `ts`, `rust`, or `gherkin`. |
| `session` | `string` | `"default"` | Target `instance:context` session key. |

Scripts that throw return `isError: true` (a tool execution error, rather than a JSON-RPC protocol error) with a structured JSON payload (`status: "error"`), so callers can inspect the error kind, line, column, source snippet, and captured console output cleanly.

See the [`run_script` Reference](/scripting/run-script) for the full list of globals, return shapes, module imports, configuration, and examples.

## BDD (1)

### `run_bdd`

Run Gherkin features (inline text or `.feature` files) against the session's live browser page using the same engine as `ferridriver test`, combining built-in Rust steps with JS/TS step definitions.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `gherkin` | `string` | — | Inline Gherkin feature text. Mutually exclusive with `features`. |
| `features` | `string[]` | config | Feature file paths or globs (mutually exclusive with `gherkin`). Defaults to the feature files that `[test] testMatch` names. |
| `steps` | `string[]` | config | JS/TS step-definition globs added on top of built-in Rust steps. Overrides `[test.bdd] steps`. |
| `tags` | `string` | — | Tag filter expression, such as `@smoke and not @wip`. |
| `grep` | `string` | — | Case-insensitive substring filter on scenario names. |
| `dry_run` | `boolean` | `false` | Parse and report scenarios and steps without executing them. |
| `fail_fast` | `boolean` | `false` | Stop after the first failing scenario. |
| `strict` | `boolean` | `true` | Treat undefined or pending steps as failures. Inherits `[test].strict` (default `true`). |
| `step_timeout` | `integer` | config | What one step may take, in milliseconds. A `setDefaultTimeout` in the step files wins. |
| `language` | `string` | — | Gherkin keyword language for feature files (for example, `en`, `de`, `fr`). |
| `world_parameters` | `object` | config | JSON object exposed to JS steps as `this.parameters`. |
| `session` | `string` | `"default"` | Target `instance:context` session key. |

See [BDD Overview](/bdd/overview) and [BDD JS / TS API](/bdd/javascript-api) for writing Gherkin features and step definitions.

## WebMCP (2)

Call tools that web pages expose directly to agents through [WebMCP](/scripting/webmcp). Enable it in Chromium by setting `args = ["--enable-features=WebMCP"]` under `[browser]` in `ferridriver.toml`; Firefox also supports WebMCP via the `dom.modelcontext.enabled` preference.

### `webmcp_tools`

List tools registered across every frame, including each tool's name, title, description, JSON input schema, hints (`readOnly`, `consequential`, `untrustedContent`, `debugging`, `autosubmits`, and `form` for declarative form tools), and owning frame.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `timeout` | `integer` | page default | Milliseconds to wait for the page to respond. |
| `session` | `string` | `"default"` | Target `instance:context` session key. |

### `webmcp_call`

Invoke a page-registered WebMCP tool and return its JSON result. The page executes the tool directly, so it may navigate or await user interaction. Calls exceeding `timeout` cancel via the tool's `AbortSignal`.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `name` | `string` | required | Tool name as reported by `webmcp_tools`. |
| `input` | `object` | `{}` | JSON object matching the tool's input schema. |
| `frame` | `string` | — | Frame name or URL when multiple frames register the same tool name. |
| `timeout` | `integer` | page default | Milliseconds before canceling the call in the page (`0` waits without limit). |
| `session` | `string` | `"default"` | Target `instance:context` session key. |

`navigate` and `page` actions that load or switch tabs append a `### WebMCP tools` section whenever the main frame registers tools, so agents discover them automatically.

## Files (2)

Only with `--files-dir <dir>` or `[mcp.files] dir`, see [Keeping files](/mcp/setup#keeping-files).

### `list_files`

List the files of the session: those the directory held at the start, and everything the browser has downloaded since, which no script has to wait for. Takes no parameters. Each file has:

| Field | |
|-------|---|
| `name` | Its name in the directory. The name the site suggests without what could lead out of the directory, and with ` (2)` and so on when it is taken. |
| `url` | Where it was downloaded from, without the query. Absent for a file that was there at the start. |
| `state` | `pending`, `saved`, or `failed` with a `reason`: too large, too many, not finished in time, cancelled. |
| `bytes`, `sha256`, `path` | Of a saved file. A script gives `path` to `setInputFiles`. |

### `read_file`

Read the text of a saved file: a PDF page by page, a CSV as one JSON array for each row, JSON and plain text as they are.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `name` | `string` | required | The name `list_files` gives. |
| `as` | `"pdf" \| "csv" \| "json" \| "text"` | what the file looks like | Read it as this. |
| `from` | `integer` | `1` | The page of a PDF, or the row of a CSV, to begin at. |
| `offset` | `integer` | `0` | Characters to skip, counted from there. |
| `max_chars` | `integer` | `32000` | The most characters to answer with. What is left is for the next call, whose `from` and `offset` the answer names. |
| `overlap` | `integer` | `0` | Also answer with the characters on either side, as `before` and `after`. |

The text is marked as untrusted page content, and declared secrets are taken out of it, also one that a part would have cut in two. The file is read in a process of its own that ends at 512 MiB of memory or 20 seconds. See [Files](/api/data-tools#files) for what each kind gives.

## Introspection (1)

### `ferridriver_extensions`

Inspect loaded extensions or hot-reload them from disk without restarting the MCP server.

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `action` | `string` | `"list"` | `"list"` reports the live registry; `"reload"` re-reads, re-bundles, and re-installs every configured extension from disk first, then reports the new registry. |
| `include_schema` | `boolean` | `false` | Include each tool's full JSON `inputSchema` and `outputSchema` in the output. |

Passing `action: "reload"` replaces promoted tools in place, sends a `tools/list_changed` notification when the advertised tool set changes, and recycles live session script VMs so open sessions pick up your edited code on the next call while preserving their browser pages, cookies, `vars`, and persistent processes. The report also includes any load errors (such as unmet `ferridriver.requires`) and operator policy conflict warnings.

## Visual annotation (1)

### `annotate`

Ask a person to pin elements on the page and return their notes with source, styles, and screenshots, or verify an edit against earlier pins. Off under `--sandbox strict` unless `--annotate-mode` allows it, and with `--no-annotate`. See [Visual annotations](/mcp/annotations).

## The view of a page

`navigate`, `page` and `snapshot` show a page the same way, and so does [`page.snapshotForAI()`](#in-scripts) in a script:

```text title="snapshot"
### Page
- URL: https://shop.example.com/orders/1042
- Title: Order 1042

### Snapshot
- heading "Order 1042" [level=1]
- text: Order total: 42.50 EUR
- text: Read link "the terms" [ref=e1] before paying.
- textbox "Your name" [ref=e2] [required]: Salama
- combobox "Country" [ref=e3]: Ghana (options: Estonia | Ghana | Peru)
- table "Items"
  - row: Item | Total |
  - row: Blue mug | 42.50 EUR | button "Remove" [ref=e4]
- canvas [ref=e5] [no text, 320x160]
- clickable "Open the drawer" [ref=e6]
- iframe "Payment" [from https://pay.example.com]:
  - button "Pay" [ref=f2e1]
```

- **Text** is there as a person sees it, in the order of the page, with what is in shadow trees and frames. What is hidden stays out: by a style, under a closed `details`, off the page, without size or contrast of its own. Text that is scrolled out of sight is in the view.
- **`clickable`** is something that reacts to a click but has no role that says so.
- **`[no text, 320x160]`** marks a picture, canvas or video with nothing to read. Take a `screenshot` with its ref as the `selector`.
- **Frames** are read whatever site they are from. One that cannot be read says why.
- **States** follow the ref: `[checked]`, `[disabled]`, `[expanded]`, `[collapsed]`, `[selected]`, `[pressed]`, `[required]`, `[readonly]`, `[invalid]`, `[current]`, `[focused]`. The value of a field is after the colon, a password as dots.

What the view says itself is in square brackets, or on a line of its own that starts with `…`. Where a page writes the same, in its text, its title, a name or an address, the view shows it changed (`[ ref=e1]`, `...`), so a page cannot hand out a ref.

### What does not fit

A view over `max_chars` is folded in its longest tables, lists and stretches of text, no further than it takes to fit, so that their end and what comes after them stay. One that is still too long ends early. Both say how much is missing and the call that gets it:

```text
  - row: #1049 | Customer 49 | Paid | 186.30 EUR | button "Edit" [ref=e62]
  … 450 more like these, 24119 characters: snapshot(offset=3817, end=27936)
… 5120 more characters: snapshot(offset=32011)
```

### Refs

A ref is the selector `aria-ref=e12`, in `snapshot`, `screenshot` and `search_page` and in every method of a script that takes a selector; `page.getByRef('e12')` is the same. A ref in a frame starts with the number of the frame (`f2e5`) and finds its way there by itself. Only what can be acted on has one.

An element keeps its ref as long as it is on the page under the same role and name, and no other element ever gets it. An action by a ref whose element is gone fails at once, with the advice to take a new snapshot, instead of waiting.

:::tip Prefer semantic locators in scripts you keep
A ref is good for the page that is open. In a test, use `page.getByRole`, `page.getByLabel` and the like, which find the element on the next visit too.
:::

### In scripts

`page.snapshotForAI({ selector, interactiveOnly, depth, track, offset, end, maxChars, timeout })` resolves to `{ full, incremental, unchanged }`: the view, what changed since the last call with the same `track`, and whether nothing did. `incremental` is missing when there is nothing to compare with, and when so much changed that `full` is the shorter answer. Without `maxChars` the view is whole.

## Untrusted page-content framing

When the server runs with `--frame-untrusted` or `--sandbox strict` (or `[mcp] frameUntrusted = true`), outputs derived from untrusted web pages (`snapshot`, `search_page`, and `webmcp_call`) are wrapped in structural boundary tags:

```xml title="untrusted-page-content"
<untrusted-page-content origin="https://example.com">
...
</untrusted-page-content>
```

Any embedded `</untrusted-page-content>` sequence inside page text is neutralized before wrapping so hostile page content cannot close the boundary early.
