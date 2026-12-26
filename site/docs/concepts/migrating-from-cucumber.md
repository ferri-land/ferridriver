---
title: Migrating from Cucumber
description: Run a cucumber-js project as it is, with its configuration, profiles, steps and formatters, and what is different.
---

# Migrating from Cucumber

Run `ferridriver test` where you ran `cucumber-js`:

```bash title="terminal"
ferridriver test
ferridriver test --profile ci
```

It reads `cucumber.json`, `cucumber.yaml`, `cucumber.yml` or `cucumber.js` (also `.cjs`, `.mjs` and `.ts`), finds features and support code where `cucumber-js` does, and serves `@cucumber/cucumber` to your steps. Neither Node.js nor `node_modules/@cucumber` is needed. TypeScript is compiled without `requireModule` or a loader.

If there is a `ferridriver.toml` or `playwright.config.ts` as well, that is used and the cucumber file is not.

## Options

| cucumber-js | Here |
| --- | --- |
| `paths`, `import`, `require` | `features` and `steps` |
| `tags`, `language`, `strict`, `dryRun`, `worldParameters` | The same in `[test.bdd]` |
| `order` | `[test.bdd] order`, and `[test] shuffle` for `random` |
| `failFast` | `[test] maxFailures = 1` |
| `name`, `shard` | `[test] grep`, `shard` |
| `parallel` | `workers`; one without it |
| `retry`, `retryTagFilter` | `retries`, `retryTagFilter` |
| `format`, `formatOptions` | [Reporters](#formatters) |
| `requireModule`, `loader`, `backtrace`, `forceExit`, `workerOptions` | Not needed |
| `publish`, `plugin`, `pluginOptions` | Nothing: a warning says so |

As there, a step has five seconds unless `setDefaultTimeout` or `{ timeout }` says otherwise, and a scenario has no limit. A profile replaces `default`, it does not add to it.

An option `cucumber-js` does not have is an error rather than ignored.

## Formatters

| Formatter | Reporter |
| --- | --- |
| `progress` | `dot` |
| `progress-bar` | `progress` |
| `summary` | `failures` |
| `pretty` | `list` |
| `html` | `cucumber-html`, the same page |
| `json` | `cucumber-json` |
| `message` | `messages` |
| `junit`, `rerun`, `usage`, `usage-json` | The same |
| `snippets` | In every report of an undefined step |

`"html:reports/cucumber.html"` writes to that file, and `formatOptions` go to the reporter of that name. Formatters of your own have to become [reporters](/test-runner/reporters).

The messages and the JSON are tested against Cucumber's own [compatibility kit](https://github.com/cucumber/compatibility-kit).

## What is different

- **`setParallelCanAssign`** follows `parallelCanAssignHelpers.atMostOnePicklePerTag([...])`. For any other rule, give the scenarios that must not meet a [`@lock:name` tag](/bdd/hooks) or the step a [`lock`](/bdd/javascript-api#steps-that-share-something).
- **`BeforeAll` and `AfterAll`** run once in each worker, as there, and `globalSetup` and `globalTeardown` once in a run.
- **A retry starts afresh.** The scenario runs in a new worker, so what a module kept in a variable is gone.
- **`process.env`** has the variables that `[scripting]` [allows](/scripting/sandbox).

## What you gain

`this.page`, `this.context` and `this.browser` are there when a step uses them, with no hook to launch a browser. A scenario whose steps cannot come by the page gets none, so an API suite starts none. Traces, videos, sharding, snapshots, UI mode and the [built-in steps](/bdd/steps) work too; to have those steps, move the configuration to a `ferridriver.toml`.
