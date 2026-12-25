---
title: Capabilities
description: The commands a script or a step may run, where the browser may navigate, and signing requests.
---

# Capabilities

What scripts, tests and steps may do is set in `ferridriver.toml`. What an extension may do is granted to each one: see [Extensions](/scripting/extensions).

## Commands

A script runs only the commands that `[scripting.allow.commands]` names. Each entry is either a shell string (`sh -c <string>`) or a spec object.

```toml title="ferridriver.toml"
[scripting.allow.commands]
headSha = { run = ["git", "rev-parse", "HEAD"], output = "text" }
clone = { run = ["git", "clone", "${url}", "${dest}"], timeoutMs = 60000, env = ["SSH_AUTH_SOCK"] }
```

```ts title="scripts/check-sha.ts"
import { commands } from "ferridriver";

const sha = await commands.run("headSha");
```

### Spec object fields

| Field | Default | Meaning |
|-------|---------|---------|
| `run` | required | String (`sh -c <string>`) or string array (direct exec without a shell). |
| `timeoutMs` | — | Per-call timeout in milliseconds. Kills the entire process group on expiry. |
| `env` | `[]` | Host environment variable names to forward (otherwise only `PATH` is inherited). |
| `cwd` | — | Working directory for the command. |
| `output` | `"text"` | Stdout parser: `"text"` (trimmed string), `"json"` (parsed JSON; invalid throws), or `"lines"` (array of non-empty trimmed lines). |
| `persistent` | `false` | Run as a long-lived session process (see below). |

### Invocation rules

```ts title="scripts/run-command.ts"
const out = await commands.run("name", { var1: "value1", var2: 42 });
const res = await commands.exec("name", { var1: "value1" }); // { exitCode, success, stdout, stderr }
```

- Calling an undeclared command name throws.
- `commands.run(name, vars?)` parses stdout according to `output` and throws on non-zero exit status, timeout, or output exceeding 8 MiB (killing the whole process group on timeout).
- `commands.exec(name, vars?)` returns `{ exitCode, success, stdout, stderr }` without throwing on a non-zero exit code.
- `${name}` placeholders are substituted strictly: every placeholder must be supplied, and every value must be a string, number, or boolean. Missing keys or object/array values throw.
- **Argv form** (`run: [...]`) passes each value directly as a literal OS argument — shell metacharacters are completely inert. **Shell form** (`run: "..."`) single-quote-escapes each interpolated value. Prefer argv form unless you genuinely need shell pipelines.

:::warning Shell-form trust boundary
A shell-form `run` string is author-supplied code executing with the server process's authority — `$(...)`, `&&`, `|`, and redirections are active, and only `${values}` are escaped.

- **Template** = trusted code you commit; **values** = untrusted data.
- Never write a shell template that re-evaluates an interpolated value (such as `sh -c "${x}"` or `eval ${x}`), as that defeats escaping.
- Prefer argv arrays whenever possible to eliminate the shell entirely.
:::

### Persistent commands (servers & watchers)

Set `persistent: true` for long-running processes such as dev servers, interactive REPLs, or watchers. Their lifetime is tied to the **session**, not a single call:

```toml title="ferridriver.toml"
[scripting.allow.commands]
dev = { run = "npm run dev", persistent = true }
```

```ts title="scripts/with-server.ts"
const proc = commands.start('dev');   // synchronous -> { name, pid }; idempotent if running
await commands.waitForOutput('dev', 'listening', 10_000);
const s = commands.status('dev');     // synchronous -> { name, running, pid, exitCode, stdout, stderr }
await commands.stop('dev');           // SIGKILLs the process group
return { proc, s };
```

Persistent and interactive processes expose the following methods on `commands`:

- **`start(name, vars?)`** (synchronous) — starts a `persistent: true` command and returns `{ name, pid }` (idempotent while running).
- **`open(name, vars?)`** (synchronous) — opens an interactive command session with piped stdio and returns `{ name, pid }`.
- **`write(name, data)`** (async) — writes a string to stdin (`null` closes stdin).
- **`read(name, timeoutMs?)`** (async) — reads the next available stdout chunk (`null` on EOF).
- **`wait(name, timeoutMs?)`** (async) — waits for the process to exit and resolves with its exit code.
- **`waitForOutput(name, text, timeoutMs?)`** (async) — waits until `text` appears in stdout and returns the accumulated output.
- **`status(name)`** (synchronous) — returns `{ name, running, pid, exitCode, stdout, stderr }` with the trailing ~64 KiB of stdout and stderr from a bounded ring buffer.
- **`stop(name)`** (async) — kills the process group.

- Mixing one-shot `run` / `exec` with `persistent: true` (or `start` / `status` / `stop` with one-shot specs) throws.
- Persistent processes survive script-VM rebuilds (timeouts, OOMs, browser relaunches) and stop automatically when the session closes, idles out, or the server exits. Each session supports up to 16 concurrent persistent processes.

## Network

`[scripting.permissions] net` limits the hosts that `fetch` and `request` of a script may reach. See [Sandbox](/scripting/sandbox). To limit where the browser goes, set `[browser.policy]`.

## Browser navigation egress policy (`[browser.policy]`)

Configure `[browser.policy]` (or `[mcp.browser.policy]` for MCP-only overrides) in `ferridriver.toml` to restrict which URLs the browser may navigate to via MCP `navigate` and `page(action = "new")`:

```toml title="ferridriver.toml"
[browser.policy]
allowNavigate = ["example.com", "*.example.com", "api.partner.io:8443"]
denyNavigate = ["admin.example.com"]
blockPrivateNetworks = true
allowSchemes = ["http", "https"]
```

| Field | Default | Meaning |
|-------|---------|---------|
| `allowNavigate` | `[]` | Exact hosts, subdomain wildcards (`*.example.com`), `host:port`, or URL/path globs. Empty allows all non-denied hosts. |
| `denyNavigate` | `[]` | Patterns that are always rejected. Takes precedence over `allowNavigate`. |
| `blockPrivateNetworks` | `false` | Blocks loopback (`127.0.0.0/8`, `::1`), RFC 1918, CGNAT (`100.64.0.0/10`), link-local / cloud metadata (`169.254.0.0/16`, `fe80::/10`), IPv6 ULA (`fc00::/7`), IPv4-mapped IPv6 (`::ffff:0:0/96`), NAT64 (`64:ff9b::/96`), 6to4 (`2002::/16`), and `localhost` / `*.localhost`. Performs async DNS resolution to defend against DNS rebinding. |
| `allowSchemes` | `["http", "https"]` | Permitted URL schemes (`about:blank` is always allowed for initial blank tab creation). |

## Origin-scoped blind secret injection (`[secrets.scoped]` and `secrets.fill`)

To fill credentials into web pages without exposing plaintext values to scripts or LLM context, declare origin-scoped secrets under `[secrets.scoped.<NAME>]`:

```toml title="ferridriver.toml"
[secrets.scoped.APP_PASSWORD]
env = "APP_PASSWORD"
origins = ["https://app.example.com", "https://*.example.com"]
```

Inside `run_script`, the `secrets` global exposes two safe methods:

- **`await secrets.fill(selector, name)`** — verifies that `page.url()` matches one of the secret's `origins`, confirms the target element is not inside a cross-origin iframe (checking the element's owning frame origin as well), and fills the element without returning plaintext.
- **`secrets.list()`** — returns `{ name, origins }[]` metadata only (never secret values).

Every resolved scoped secret value is automatically registered with the output redactor so console logs, errors, and MCP responses never leak plaintext.

## RFC 9421 Web Bot Auth signing (`[webBotAuth]`)

To authenticate automated traffic cryptographically with Ed25519 HTTP Message Signatures (RFC 9421 / Web Bot Auth) without relying on static IP allowlists or shared bypass secrets, configure `[webBotAuth]` in `ferridriver.toml`:

```toml title="ferridriver.toml"
[webBotAuth]
enabled = true
signatureAgent = "https://agent.example.com/.well-known/http-message-signatures-directory"
privateKeyEnv = "WEB_BOT_AUTH_PRIVATE_KEY"
label = "sig1"
tag = "web-bot-auth"
validitySecs = 300
origins = ["https://app.example.com", "https://*.example.com"]
```

| Field | Default | Meaning |
|-------|---------|---------|
| `enabled` | `false` | Enables RFC 9421 signing for matching outbound requests. |
| `signatureAgent` | required | HTTPS URL of the agent's public key directory (`/.well-known/http-message-signatures-directory`), emitted as an RFC 8941 quoted string in `Signature-Agent`. |
| `keyId` | derived | Optional `keyid` override. Defaults to the RFC 7638 SHA-256 JWK thumbprint of the Ed25519 public key. |
| `privateKeyEnv` | — | Environment variable holding a PKCS#8 PEM private key or raw 32-byte base64url Ed25519 seed (mutually exclusive with `privateKeyPath` and `privateKeyPem`). |
| `privateKeyPath` | — | Path to a PKCS#8 PEM private key file. |
| `privateKeyPem` | — | Inline PKCS#8 PEM private key (intended for ephemeral/local tests; redacted from debug output). |
| `label` | `"sig1"` | RFC 9421 signature dictionary label. |
| `tag` | `"web-bot-auth"` | RFC 9421 `tag` parameter. |
| `validitySecs` | `300` | Signature lifetime in seconds (`expires = created + validitySecs`, maximum `3600`). |
| `includeMethod` | `false` | Also cover `"@method"` in the signature base alongside `"@authority"` and `"signature-agent"`. |
| `includePath` | `false` | Also cover `"@path"` in the signature base. |
| `origins` | `[]` | Allowlisted RFC 6454 origin patterns. Empty signs nothing (fail-closed). |

Outbound `HttpClient` requests receive fresh `Signature-Agent`, `Signature-Input`, and `Signature` headers only when the request origin matches `origins`. Non-allowlisted third-party origins never receive signatures, and cross-origin redirects off the allowlist strip all signature headers before following the redirect.

## What the extensions may do

`ferridriver ext check` lists every extension with what it may do, and so does the MCP tool `ferridriver_extensions`. Run either before you deploy a server.
