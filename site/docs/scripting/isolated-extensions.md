---
title: Isolated extensions
description: Give an agent tools of your own, each extension in a realm that holds only what you granted it.
---

# Isolated extensions

An isolated extension is one module that adds tools to the MCP server. It runs in a JavaScript realm of its own and has what you granted it, nothing else: without `net` there is no `fetch`, and it never sees your scripts, your tests or another extension.

These have a table each in the config. The modules listed in `extensions.paths` are the older kind, described in [Extensions](./extensions.md), which share one realm.

## Write one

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
});
```

```toml
[extensions.acme]
path = "./extensions/acme.ts"
settings = { region = "eu" }
```

The agent sees `acme_login`: the name of the table, then that of the tool.

`input`, `output` and `settings` take plain JSON Schema, or a library that follows Standard Schema and can say what its schemas are in JSON Schema, such as Zod 4.2 or ArkType. Input is checked before `run` is called and output after it.

| A tool | |
|---|---|
| `description` | What the agent chooses it by |
| `title` | Name to show people |
| `input`, `output` | Schemas. A tool without `input` takes nothing |
| `timeoutMs` | Longest one call may take, 60000 if not given |
| `hints` | `readOnly`, `destructive`, `idempotent`, `openWorld`: what a client may assume. Nothing checks them |
| `run` | Called with `input`, `settings`, `signal`, and with `page` and `run` if they were granted |

## Permissions

| | Lets it |
|---|---|
| `net` | `fetch` and open a `WebSocket` to these hosts: `api.example.com`, `*.example.com`, `localhost:3000` |
| `run` | call `run(program, args)` for these, each with the arguments it must begin with: `git status` |
| `read`, `write` | use `node:fs` on these files and directories, relative to the extension's own |
| `page` | `"control"`: act on the page of the session it is called in |

What the extension lists is a request. What it gets depends on where it is from:

- A module below the directory of the config that names it is your own code, and gets what it asks for.
- Anything else gets nothing until you say so: a package in `node_modules`, a file elsewhere, or a link to one. It does not load, and the error names what is missing.

```toml
[extensions.audit]
path = "@acme/audit"
allow = { net = ["api.example.com"] }
```

With an `allow`, your own extension is held to it as well. An extension that asks for more than it was granted does not load, so it cannot fail halfway through a call.

With `[mcp] sandbox = "strict"` no extension may run programs or touch files, whatever `allow` says.

Two of these are wide. With `page` an extension can send data wherever the browser can go, and a program it may run has all your rights.

## Hooks

A hook is asked before something happens, or told once it has.

```ts
export default defineExtension({
  name: 'guard',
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
});
```

| Hook | When | May answer |
|---|---|---|
| `approval` | Before a form is submitted, a request changes something (`POST`, `PUT`, `DELETE`), or a tool of the page is called | `{ refuse: why }` |
| `locator:failed` | An action such as a click found no element. Never for an assertion | `{ selector, reason?, confidence? }`, tried once |
| `tool:before` | Before any tool of the MCP server is called | `{ refuse: why }` |
| `tool:after` | Once that tool has ended. Nothing waits for it | |

No answer allows it. Every extension is asked in the order of their names, up to the first that refuses, and an extension can never allow what another part of ferridriver refused. One that throws, answers something else, or takes longer than `timeoutMs` (10000 if not given) has refused. `ferridriver_extensions` is the one tool no hook is asked about, so you can always reload an extension that refuses everything.

An extension shares what it keeps between its tools and its hooks, within one session.

A package is granted hooks like anything else, since they show it what you do:

```toml
allow = { hooks = ["approval", "tool:before"] }
```

After a reload that adds the first `approval` or `locator:failed` hook, sessions that were already open are not asked. Open a new one.

## What it keeps

Variables of the module last for as long as the session, and each session has its own. Closing the session's browser drops them. So does reloading.

When a call is cancelled or its time is up, `signal` is aborted and the tool has a second to clean up. One that goes on after that is ended together with its realm, as is one that runs out of memory. The next call starts afresh.

## While you write it

Call `ferridriver_extensions` with `action: "reload"` to load every extension again from disk. Browsers stay open. Without an action it lists the extensions with their permissions, and why any did not load.

What an extension prints with `console` goes to the server's log.
