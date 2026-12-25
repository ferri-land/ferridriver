---
title: Extensions
description: Add tools, hooks, fixtures, steps, reporters and commands to ferridriver from one definition, holding only what you grant it.
---

# Extensions

An extension is one module that says what it is, what it adds and what it needs. The MCP server, `ferridriver test`, `ferridriver bdd` and `ferridriver run` all load the same one, and each uses the parts it has a use for.

```ts
// extensions/acme.ts
import { defineExtension } from '@ferridriver/extension';
import { z } from 'zod';

export default defineExtension({
  name: 'acme',
  permissions: { net: ['api.example.com'], page: 'control' },
  settings: z.object({ region: z.string() }),
  tools: {
    login: {
      description: 'Sign in as a test user',
      input: z.object({ user: z.string() }),
      output: z.object({ url: z.string() }),
      run: async ({ input, page, settings, signal }) => {
        const answer = await fetch(`https://api.example.com/${settings.region}/link?user=${input.user}`, { signal });
        await page.goto(await answer.text());
        return { url: page.url() };
      },
    },
  },
  test: './acme.test-side.ts',
});
```

```toml
[extensions.acme]
path = "./extensions/acme.ts"
settings = { region = "eu" }
```

`ferridriver ext types` writes the types into `node_modules` for your editor, and `ferridriver ext dev` checks the extension again on every save.

## Do you need one?

Not for your own steps, reporters or a replaced import. The config has them all:

```toml
[test]
steps = ["steps/**/*.ts"]
reporter = ["list", "./reporters/chat.ts"]

[bundler.alias]
webdriverio = "./shims/webdriverio.ts"
```

Write an extension for tools, hooks and commands, for fixtures that every test has without an import, for a reporter that holds only what you grant it, and to share any of it with other projects as one package.

## What it can add

| Key | Adds | Runs |
|---|---|---|
| `tools` | Tools for agents and scripts | In a realm of its own |
| `hooks` | A say in what ferridriver does | In a realm of its own |
| `reporters` | Where the results of a run go | In a realm of its own |
| `commands` | `ferridriver ext run acme <command>` | In a realm of its own |
| `config` | Defaults for the config | It is data |
| `test` | Fixtures, steps, hooks of Gherkin, matchers, selectors | Beside your tests |
| `modules` | Answers to imports, such as `webdriverio` | Beside your tests |

You do not choose a kind of extension. The key says where its part runs.

A realm of its own is a JavaScript world with nothing in it but what you granted: without `net` there is no `fetch`, and it never sees your scripts, your tests or another extension. Only data goes in and out.

What runs beside your tests cannot be kept apart from them, for a fixture hands a live object to a test. It has all the rights your tests have, so a package needs `test = true` before any of it runs.

## Naming them in the config

```toml
[extensions]
wdio = "ferridriver-wdio"

[extensions.audit]
path = "@acme/audit"
allow = { net = ["api.example.com"] }
settings = { level = "strict" }
```

The name is yours to choose, in lower-case letters, digits and dashes. Tools are called by it: `audit_check`. A path alone is short for the table.

A path is relative to the config that names it. Anything else is a package, looked for in `node_modules` from there, and its entry is the one Node would import. Extensions apply in the order of their names.

`--extension <path or package>` adds one for a single `ferridriver run` or session. It goes by the name in its definition.

## Permissions

| | Lets it |
|---|---|
| `net` | `fetch` and open a `WebSocket` to these hosts: `api.example.com`, `*.example.com`, `localhost:3000` |
| `run` | call `run(program, args)` for these, each with the arguments it must begin with: `git status` |
| `read`, `write` | use `node:fs` on these files and directories, relative to the extension's own |
| `page` | `"control"`: act on the page of the session it is called in |
| `secrets` | send these entries of `[secrets.scoped]`, without seeing them |
| `sidecars` | talk to these processes of `[[sidecars]]` |
| `hooks` | be asked. An extension asks for these by having them |
| `test` | run beside the tests. An extension asks for this by having `test` or `modules` |

What the extension lists is a request. What it gets depends on where it is from:

- A module below the directory of the config that names it is your own code, and gets what it asks for.
- Anything else gets nothing until you say so with `allow`: a package in `node_modules`, a file elsewhere, or a link to one.

With an `allow`, your own extension is held to it as well. An extension that asks for more than it was granted does not load, and the error names what is missing, so it cannot fail halfway through a call.

With `[mcp] sandbox = "strict"` no extension may run programs or touch files, whatever `allow` says.

Three of these are wide. With `page` an extension can send data wherever the browser can go. A program it may run has all your rights. So has what runs beside your tests.

### Installed packages stay what you looked at

`allow` names a package and not what is in it. `ferridriver ext lock` writes what every installed extension is now into `ferridriver.lock`, beside the config. From then on one whose code or requests have changed does not load, until you have looked at it and run the command again. Your own extensions are not in it.

## Tools

| | |
|---|---|
| `description` | What the agent chooses it by |
| `title` | Name to show people |
| `input`, `output` | Schemas. A tool without `input` takes nothing |
| `timeoutMs` | Longest one call may take, 60000 if not given |
| `hints` | `readOnly`, `destructive`, `idempotent`, `openWorld`: what a client may assume. Nothing checks them |
| `run` | Called with `input`, `settings` and `signal`, and with what was granted: `page`, `run`, `secrets`, `sidecars` |

`input`, `output` and `settings` take plain JSON Schema, or a library that follows Standard Schema and can say what its schemas are in JSON Schema, such as Zod 4.2 or ArkType. `jsonSchema<{ user: string }>({ ... })` gives JSON Schema a type. Input is checked before `run` is called and output after it.

A script calls the same tools, by the same names, and so does a test:

```ts
const { url } = await tools.acme_login({ user: 'sam' });
```

### Secrets

```ts
permissions: { net: ['api.example.com'], secrets: ['API_TOKEN'] },
// in a tool
await fetch(url, { headers: { authorization: `Bearer ${secrets.API_TOKEN}` } });
```

`secrets.API_TOKEN` is a stand-in. Where it stands in a header, the value takes its place on the way out, and only to the `origins` that `[secrets.scoped.API_TOKEN]` names. A request that carries a secret follows no redirect.

## Hooks

A hook is asked before something happens, or told once it has.

```ts
hooks: {
  approval: {
    filter: { urls: ['https://shop.example.com/**'] },
    run: ({ event }) => {
      if (event.url.endsWith('/pay')) return { refuse: 'A person has to pay.' };
    },
  },
  'tool:before': {
    filter: { tools: ['run_*'] },
    run: () => ({ refuse: 'No scripts on this server.' }),
  },
},
```

| Hook | When | May answer |
|---|---|---|
| `approval` | Before a form is submitted, a request changes something (`POST`, `PUT`, `DELETE`), or a tool of the page is called | `{ refuse: why }` |
| `locator:failed` | An action such as a click found no element. Never for an assertion | `{ selector, reason?, confidence? }`, tried once |
| `tool:before` | Before a tool is called: any of the MCP server, and `tools.*` in a script or test | `{ refuse: why }` |
| `tool:after` | Once that tool has ended. Nothing waits for it | |

The MCP server, `ferridriver test`, `ferridriver bdd` and `ferridriver run` all ask them, in every context and on every browser. No answer allows it. Every extension is asked in the order of their names, up to the first that refuses, and an extension can never allow what another part of ferridriver refused. One that throws, answers something else, or takes longer than `timeoutMs` (10000 if not given) has refused. `ferridriver_extensions` is the one tool no hook is asked about, so you can always reload an extension that refuses everything.

After a reload that adds the first `approval` or `locator:failed` hook, sessions that were already open are not asked. Open a new one.

In a run of tests, one realm of each extension answers for the whole run, whichever worker asks. `approval` is about what a page does: a request that a test sends itself, with `request.post()` or `fetch()`, is not asked about.

## Beside the tests

`test` is the path of a module, from the extension's own. It is an ordinary module of the test API, loaded before your files:

```ts
// extensions/acme.test-side.ts
import { expect, selectors } from '@ferridriver/test';
import { Given } from '@cucumber/cucumber';

// Every test has these, without an import.
export const fixtures = {
  account: async ({ page }, use) => { await use(await signUp(page)); },
};

expect.extend({ toBeSettled: (order) => ({ pass: order.settled, message: () => 'not settled' }) });

Given('a signed-in user', async ({ page }) => { /* ... */ });
```

Fixtures compose as `test.extend` does: a later extension with a fixture of the same name has the earlier one as its own argument.

`modules` answers imports, so a suite written for another tool runs unchanged. Whoever imports the specifier gets the one instance.

```ts
modules: { webdriverio: './modules/webdriverio.ts', '@wdio/globals': './modules/globals.ts' },
```

An import has one answer. Two extensions that want the same one, or one that wants a specifier of ferridriver, Playwright, Cucumber or Node, end the run. An entry of `[test] moduleAliases` wins over both.

## Config defaults

```ts
config: { test: { builtinSteps: false, browser: { use: { testIdAttribute: 'data-qa' } } } },
```

It is nested as a config file nests it, and below every file, environment variable and flag. `extensions`, `bundler` and `scripting` cannot be set: they decide how the extension itself was found and compiled.

## Reporters

```ts
permissions: { net: ['hooks.example.com'] },
reporters: {
  chat: {
    run: async ({ event, options }) => {
      if (event.type === 'runFinished') await fetch(options.url, { method: 'POST', body: JSON.stringify(event.totals) });
    },
  },
},
```

A config names it like any other, with its options beside the name:

```toml
[[test.reporter]]
name = "acme_chat"
url = "https://hooks.example.com/releases"
```

It is told of one event after another, and the run waits for it at the end.

## Commands

```ts
commands: {
  deploy: {
    description: 'Deploy the demo shop',
    input: jsonSchema<{ env: string; replicas?: number; dry?: boolean }>({
      type: 'object',
      required: ['env'],
      properties: {
        env: { type: 'string', enum: ['staging', 'production'], description: 'Where to' },
        replicas: { type: 'integer', default: 1 },
        dry: { type: 'boolean' },
      },
    }),
    run: ({ input }) => `deploying to ${input.env}`,
  },
},
```

```bash
ferridriver ext run acme                                   # the commands it has
ferridriver ext run acme deploy --help                     # what one takes
ferridriver ext run acme deploy staging --replicas 3 --dry
```

`input` is JSON Schema or a Standard Schema, as for a tool. A word without a name is the next one `required`, `--no-dry` is false, and a list takes its `--name value` more than once. Words that do not fit end the command before it runs, with its usage. The words themselves are always there as `args`.

What it returns is printed. One that throws exits non-zero.

## What it keeps

Variables of the module last for as long as the session, and each session has its own. Closing the session's browser drops them, and so does reloading. What runs beside the tests is loaded into the realm of each worker.

When a call is cancelled or its time is up, `signal` is aborted and the tool has a second to clean up. One that goes on after that is ended together with its realm, as is one that runs out of memory. The next call starts afresh.

## While you write it

- `ferridriver ext check` loads your extensions and type-checks them: what each asks for, what it adds, and what is wrong. It exits non-zero when anything is.
- `ferridriver ext dev` does that again on every save.
- `ferridriver test` and `ferridriver bdd` with `--watch` or `--ui` load your extensions again before each run, and run again when a file beside one changes, also outside the project. Its config defaults and reporters stay as they were at the start.
- In an MCP client, call `ferridriver_extensions` with `action: "reload"`. Browsers stay open. Without an action it lists the extensions with their permissions, and why any did not load.

What an extension prints with `console` goes to the log.
