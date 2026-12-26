// Types of `@ferridriver/extension`.
//
// An extension is a module whose default export is what `defineExtension` returns.
// What it is called with depends on what its permissions name, and so do these types:
// a tool of an extension that did not ask for a page is given none.

import type {
  BrowserSection,
  FerridriverConfig,
  FerridriverTestConfig,
  FixtureValue,
  Page,
  Sidecars,
  TestFixtures,
} from '@ferridriver/test';

/** What an extension asks for. The user grants it, or the extension is not loaded. */
export interface Permissions {
  /** Hosts `fetch` may reach: `api.example.com`, `*.example.com`, `localhost:3000`. */
  net?: readonly string[];
  /** Programs `run` may start, with the arguments they must begin with: `git`, or `git status`. */
  run?: readonly string[];
  /** Files and directories `node:fs` may read, relative to the extension or absolute. */
  read?: readonly string[];
  /** Files and directories `node:fs` may write. */
  write?: readonly string[];
  /** The page a tool is called on, and with it whatever the browser can reach. */
  page?: 'control';
  /** Secrets of `[secrets.scoped]` that `fetch` may send, each to the origins the config names for it. */
  secrets?: readonly string[];
  /** Processes of `[[sidecars]]` to talk to. */
  sidecars?: readonly string[];
}

/** Standard Schema, with what it is in JSON Schema: Zod 4.2, ArkType and others. */
export interface StandardSchema<Input = unknown, Output = Input> {
  readonly '~standard': {
    readonly version: 1;
    readonly vendor: string;
    readonly validate: (value: unknown) => unknown;
    readonly jsonSchema: {
      readonly input: (options: { readonly target: string }) => Record<string, unknown>;
      readonly output: (options: { readonly target: string }) => Record<string, unknown>;
    };
    readonly types?: { readonly input: Input; readonly output: Output } | undefined;
  };
}

/** Plain JSON Schema. It types nothing by itself: see `jsonSchema`. */
export type JsonSchema = { readonly '~standard'?: never; readonly [keyword: string]: unknown };

export interface CommandResult {
  /** Absent when a signal ended it. */
  code?: number;
  stdout: string;
  stderr: string;
}

export type Run = (program: string, args?: readonly string[], options?: { timeoutMs?: number }) => Promise<CommandResult>;

/** What every function of an extension is called with. */
export type Granted<Settings, Held extends Permissions> = {
  settings: Settings;
  /** Aborted when the call is cancelled or its time is up. A second is left to clean up. */
  signal: AbortSignal;
} & (Held extends { run: readonly string[] } ? { run: Run } : unknown) &
  (Held extends { sidecars: readonly string[] } ? { sidecars: Sidecars } : unknown) &
  (Held extends { secrets: readonly (infer Name extends string)[] }
    ? {
        /**
         * What stands for each secret. Put it in a header of a request, and the
         * value takes its place on the way out.
         */
        secrets: { readonly [Secret in Name]: string };
      }
    : unknown);

/** What a tool is called with. */
export type Call<Input, Settings, Held extends Permissions> = { input: Input } & Granted<Settings, Held> &
  (Held extends { page: 'control' } ? { page: Page } : unknown);

/** A schema that makes a `Value` of what it accepts. */
export type SchemaOf<Value> = StandardSchema<unknown, Value> | JsonSchema;

/** What an agent may assume of a tool before it calls it. Nothing checks these. */
export interface ToolHints {
  /** It changes nothing. */
  readOnly?: boolean;
  /** It may remove or overwrite something. */
  destructive?: boolean;
  /** Calling it again with the same input changes nothing more. */
  idempotent?: boolean;
  /** It reaches beyond what ferridriver has open. */
  openWorld?: boolean;
}

/** A tool, by what it is called with. */
export interface Tool<Input, Settings, Held extends Permissions> {
  title?: string;
  description: string;
  /** Without one the tool takes nothing. */
  input?: SchemaOf<Input>;
  /** Longest one call may take. A minute, unless this says otherwise. */
  timeoutMs?: number;
  hints?: ToolHints;
  run: (call: Call<Input, Settings, Held>) => unknown;
}

/** The same tool, by what it returns. */
export interface ToolOutput<Output> {
  output?: StandardSchema<Output, unknown> | JsonSchema;
  run: (call: never) => NoInfer<Output> | Promise<NoInfer<Output>>;
}

/** Why a hook does not allow what it was asked about. */
export interface Refusal {
  refuse: string;
}

/** What a hook is called with. */
export type HookCall<Event, Settings, Held extends Permissions> = { event: Event } & Granted<Settings, Held>;

export interface Hook<Event, Answer, Filter, Settings, Held extends Permissions> {
  /** What to be asked about. Everything, without one. */
  filter?: Filter;
  /** Longest one answer may take. 10 seconds, unless this says otherwise. */
  timeoutMs?: number;
  run: (call: HookCall<Event, Settings, Held>) => Answer | undefined | void | Promise<Answer | undefined | void>;
}

/** Something with consequences that is about to happen on a page. */
export interface ApprovalEvent {
  kind: 'http_mutation' | 'form_submit' | 'web_mcp_call' | 'custom';
  origin: string;
  url: string;
  /** Of the request, or the name of the page's tool. */
  method?: string;
  summary: string;
  /** SHA-256 of what is sent. */
  inputHash?: string;
  session: string;
}

/** An action that found no element. */
export interface LocatorFailedEvent {
  selector: string;
  /** `click`, `fill` and so on. */
  action: string;
  pageUrl: string;
  errorMessage: string;
  /** The elements of the frame that can be acted on. */
  pageElements: readonly PageElement[];
  session: string;
}

export interface PageElement {
  tag: string;
  ariaRole?: string;
  accessibleName?: string;
  attributes?: Readonly<Record<string, string>>;
  /** From the nearest out. */
  ancestorRoles?: readonly string[];
  siblingIndex?: number;
}

export interface Healed {
  /** Used once, in place of the one that failed. */
  selector: string;
  reason?: string;
  /** From 0 to 1. */
  confidence?: number;
}

export interface ToolBeforeEvent {
  /** As the agent calls it: `navigate`, `acme_login`. */
  tool: string;
  input: Record<string, unknown>;
  session: string;
}

export interface ToolAfterEvent extends ToolBeforeEvent {
  ok: boolean;
  durationMs: number;
}

/** Names, where `*` is any part of one. */
export interface ToolFilter {
  tools: readonly string[];
}

/** Globs, as `page.route` takes them. */
export interface UrlFilter {
  urls: readonly string[];
}

export interface Hooks<Settings, Held extends Permissions> {
  /** Asked before a form is submitted, a request changes something, or a page's own tool is called. */
  approval?: Hook<ApprovalEvent, Refusal, UrlFilter, Settings, Held>;
  /** Asked for another selector when an action finds no element. Never for an assertion. */
  'locator:failed'?: Hook<LocatorFailedEvent, Healed, UrlFilter, Settings, Held>;
  /** Asked before a tool of the MCP server is called. */
  'tool:before'?: Hook<ToolBeforeEvent, Refusal, ToolFilter, Settings, Held>;
  /** Told when that tool has ended. Nothing waits for it. */
  'tool:after'?: Hook<ToolAfterEvent, never, ToolFilter, Settings, Held>;
}

/** What a run of tests reports, one after another. `type` says which. */
export type ReporterEvent =
  | { type: 'runStarted'; totalTests: number; workers: number }
  | { type: 'workerStarted'; workerId: number }
  | { type: 'testStarted'; id: string; attempt: number }
  | {
      type: 'stepStarted';
      id: string;
      stepId: string;
      parentStepId: string | null;
      title: string;
      category: StepCategory;
      /** `file:line:column`. */
      location: string | null;
    }
  | {
      type: 'stepFinished';
      id: string;
      stepId: string;
      title: string;
      category: StepCategory;
      durationMs: number;
      error: string | null;
    }
  | { type: 'testOutput'; id: string; stream: 'stdout' | 'stderr'; text: string }
  | { type: 'testFinished'; id: string; outcome: AttemptOutcome }
  | { type: 'runHookFinished'; workerId: number; error: string | null; durationMs: number }
  | { type: 'workerFinished'; workerId: number }
  | {
      type: 'runError';
      error: string;
      stack: string | null;
      workerInfo: { workerIndex: number; parallelIndex: number } | null;
    }
  | {
      type: 'runFinished';
      status: 'passed' | 'failed' | 'timedout' | 'interrupted';
      totals: { total: number; passed: number; failed: number; skipped: number; flaky: number; durationMs: number };
    };

export type StepCategory = 'test.step' | 'expect' | 'fixture' | 'hook' | 'pw:api';

/** One attempt at a test. */
export interface AttemptOutcome {
  status: 'passed' | 'failed' | 'timedOut' | 'skipped' | 'interrupted' | 'flaky';
  /** `status` held against what the test is declared to do. */
  outcome: 'expected' | 'unexpected' | 'flaky' | 'skipped';
  expectedStatus: 'passed' | 'failed' | 'skipped';
  project?: string;
  startedAtMs?: number;
  durationMs: number;
  attempt: number;
  maxAttempts: number;
  workerIndex: number;
  /** The first of `errors`. */
  error: string | null;
  errors: { message: string; stack?: string; diff?: string; location?: string; errorContext?: string }[];
  steps: ReportedStep[];
  snapshots: ReportedSnapshot[];
  /** One in memory has `dataUrl` if it is a small image, and neither otherwise. */
  attachments: { name: string; contentType: string; path?: string; dataUrl?: string }[];
  stdout: string;
  stderr: string;
  tags: string[];
  annotations: { type: string; description?: string }[];
}

export interface ReportedStep {
  title: string;
  subtitle?: string;
  status: 'passed' | 'failed' | 'skipped' | 'pending';
  durationMs: number;
  error?: string;
  location?: string;
  steps?: ReportedStep[];
}

export interface ReportedSnapshot {
  name: string;
  status: 'passed' | 'changed' | 'missing' | 'written' | 'updated';
  diffRatio?: number;
  diffPixels?: number;
  width?: number;
  height?: number;
  message?: string;
  /** Names of attachments. */
  expected?: string;
  actual?: string;
  diff?: string;
}

export interface ExtensionReporter<Settings, Held extends Permissions> {
  /**
   * Called for each event, once the last call has ended. The run waits for the last.
   * `options` is what the config has beside the name of the reporter.
   */
  run: (call: { event: ReporterEvent; options: Record<string, unknown> } & Granted<Settings, Held>) => unknown;
}

export interface ExtensionCommand<Input, Settings, Held extends Permissions> {
  description: string;
  /**
   * What it takes, as an object. The words after its name are read by it:
   * `staging --replicas 3 --dry`, where a word without a name is the next one required.
   */
  input?: SchemaOf<Input>;
  /** As long as it likes, without one. */
  timeoutMs?: number;
  /** What it returns is printed. */
  /** `args` is the words themselves. */
  run: (call: { input: Input; args: readonly string[] } & Granted<Settings, Held>) => unknown;
}

/**
 * Defaults for the config, nested as a config file nests them. What decides which code runs is
 * not for an extension to say.
 */
export interface ConfigDefaults {
  browser?: BrowserSection;
  mcp?: FerridriverConfig['mcp'];
  test?: FerridriverTestConfig;
}

export interface ExtensionDefinition<
  Held extends Permissions,
  Settings,
  Inputs extends Record<string, unknown>,
  Outputs extends Record<string, unknown>,
  Words extends Record<string, unknown>,
> {
  /** Lower-case letters, digits and dashes. */
  name: string;
  permissions?: Held;
  settings?: SchemaOf<Settings>;
  /** By name: lower-case letters, digits, dashes and underscores. */
  tools?: { [Name in keyof Inputs]: Tool<Inputs[Name], Settings, Held> } & {
    [Name in keyof Outputs]: ToolOutput<Outputs[Name]>;
  };
  hooks?: Hooks<Settings, Held>;
  /** By name. A config has them as `<extension>_<name>`. */
  reporters?: Record<string, ExtensionReporter<Settings, Held>>;
  /** By name, for `ferridriver ext run <extension> <name>`. */
  commands?: { [Name in keyof Words]: ExtensionCommand<Words[Name], Settings, Held> };
  /** Below everything a user has set. */
  config?: ConfigDefaults;
  /**
   * A module that runs beside the tests with all their rights, by its path from this
   * one: steps, hooks and matchers, and fixtures as `export const fixtures`.
   */
  test?: string;
  /** Import specifiers answered beside the tests, each with the path of a module. */
  modules?: Record<string, string>;
}

/** Fixtures for every test, as the `test` module of an extension exports them. */
export type ExtensionFixtures<Fixtures extends object> = {
  [Name in keyof Fixtures]: FixtureValue<Fixtures[Name], TestFixtures & Fixtures>;
};

/** Say what JSON Schema accepts, so that what it checks is typed: `jsonSchema<{ user: string }>({ ... })`. */
export function jsonSchema<Value>(schema: JsonSchema): StandardSchema<Value>;

/** Say what an extension is. Its module has this as its default export. */
export function defineExtension<
  const Held extends Permissions,
  Settings,
  Inputs extends Record<string, unknown>,
  Outputs extends Record<string, unknown>,
  Words extends Record<string, unknown>,
>(
  definition: ExtensionDefinition<Held, Settings, Inputs, Outputs, Words>,
): ExtensionDefinition<Held, Settings, Inputs, Outputs, Words>;
