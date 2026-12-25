/**
 * The globals of a script that `ferridriver run` or the MCP server's `run_script`
 * runs. List this file in a tsconfig's `files` to type them.
 */
import type {
  APIRequestContext,
  AnalyzeTraceOptions,
  Artifacts,
  Browser,
  BrowserContext,
  CallableBrowserType,
  Commands,
  HeapSnapshotConstructor,
  Page,
  PerformanceReport,
  Sidecars,
  TestType,
  TotpOptions,
  Vars,
} from './index';

type Trace =
  | string
  | Uint8Array
  | ArrayBuffer
  | Array<Record<string, unknown>>
  | { traceEvents: Array<Record<string, unknown>> };

declare global {
  /** The tools of the loaded extensions, as `<extension>_<tool>`. */
  const tools: Record<string, (input?: Record<string, unknown>) => Promise<unknown>>;

  const ferridriver: {
    readonly commands: Commands;
    /** The base `test`, which `@ferridriver/test` exports. */
    readonly test: TestType;
    /** The current one-time code for a base32 secret or an `otpauth://totp/` link. */
    totp(secret: string, options?: TotpOptions): string;
    /** Analyse a Chrome performance trace into Core Web Vitals, Lighthouse scoring, and DevTools insights. */
    analyzeTrace(trace: Trace, options?: AnalyzeTraceOptions): PerformanceReport;
  };

  const vars: Vars;
  const artifacts: Artifacts;
  const sidecars: Sidecars;
  const commands: Commands;
  const request: APIRequestContext;

  // `var`, for a script may put another in their place.
  var page: Page;
  var context: BrowserContext;
  var browser: Browser;

  /** Launch a browser of your own. */
  const chromium: CallableBrowserType<{ transport?: 'pipe' | 'ws' }>;
  const firefox: CallableBrowserType;
  const webkit: CallableBrowserType;
  function analyzeTrace(trace: Trace, options?: AnalyzeTraceOptions): PerformanceReport;
  const HeapSnapshot: HeapSnapshotConstructor;
}
