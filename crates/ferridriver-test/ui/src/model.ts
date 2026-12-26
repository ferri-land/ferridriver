// The tests of a run and what became of them, as UI mode and the HTML report both show them.

export type Location = { file: string; line: number; column?: number };
export type Status = 'passed' | 'failed' | 'timedOut' | 'skipped' | 'interrupted';
/** What a test comes to: its results against what was expected of them. */
export type Verdict = 'passed' | 'failed' | 'flaky' | 'skipped' | 'running' | 'queued' | 'none';

export type Annotation = { type: string; description?: string };

export type Failure = {
  message: string;
  stack?: string;
  snippet?: string;
  diff?: string;
  errorContext?: string;
  location?: Location;
};

export type Attachment = {
  name: string;
  contentType: string;
  path?: string;
  /** Where the page can load it from. */
  url?: string;
  text?: string;
  size?: number;
};

export type Step = {
  id: string;
  title: string;
  subtitle?: string;
  category: string;
  location?: Location;
  startTime: number;
  /** Below zero while it runs. */
  duration: number;
  error?: string;
  skipped?: boolean;
  /** The source around it. */
  snippet?: string;
  hasAttachments?: boolean;
  steps: Step[];
};

export type Snapshot = {
  name: string;
  kind: 'screenshot' | 'snapshot';
  status: 'passed' | 'changed' | 'missing' | 'written' | 'updated';
  snapshot_path: string;
  failed: boolean;
  message?: string;
  expected?: string;
  actual?: string;
  diff?: string;
  previous?: string;
  diff_pixels?: number;
  diff_ratio?: number;
  width?: number;
  height?: number;
};

export type Result = {
  id: string;
  retry: number;
  repeat: number;
  worker: number;
  startTime: number;
  /** Below zero while it runs. */
  duration: number;
  /** Unset while it runs. */
  status?: Status;
  errors: Failure[];
  attachments: Attachment[];
  annotations: Annotation[];
  snapshots: Snapshot[];
  steps: Step[];
  output: { stream: 'stdout' | 'stderr'; text: string }[];
};

export type Test = {
  id: string;
  project: string;
  /** Without its file and the blocks it is in. */
  title: string;
  /** The blocks it is in, outermost first. */
  path: string[];
  file: string;
  line: number;
  tags: string[];
  annotations: Annotation[];
  expected: Status;
  results: Result[];
  verdict: Verdict;
  /** What a filter looks through, in lower case. */
  haystack: string;
};

export const isOver = (result: Result) => result.status !== undefined;

const isExpected = (test: Test, result: Result) =>
  result.status === test.expected || (result.status === 'skipped' && test.expected !== 'failed');

/** Attempts of one repetition count together: one that passed after others failed is flaky. */
export function verdictOf(test: Test): Verdict {
  if (!test.results.length) return 'none';
  if (test.results.some(result => !isOver(result))) return 'running';
  const last = new Map<number, Result>();
  let isFlaky = false;
  for (const result of test.results) {
    const before = last.get(result.repeat);
    if (before && !isExpected(test, before) && isExpected(test, result)) isFlaky = true;
    last.set(result.repeat, result);
  }
  const ends = [...last.values()];
  if (ends.some(result => !isExpected(test, result))) return 'failed';
  if (isFlaky) return 'flaky';
  return ends.every(result => result.status === 'skipped') ? 'skipped' : 'passed';
}

export const haystackOf = (test: Pick<Test, 'project' | 'file' | 'path' | 'title' | 'tags'>) =>
  [test.project, test.file, ...test.path, test.title, ...test.tags].join(' ').toLowerCase();

export const fullTitle = (test: Test) => [...test.path, test.title].join(' › ');

/** The longest that the test ran for, over its results. */
export const durationOf = (test: Test) =>
  test.results.reduce((longest, result) => Math.max(longest, result.duration), -1);

export const lastFailed = (test: Test) => test.results.findLast(result => result.errors.length) ?? test.results.at(-1);

/** A module, or all of a package, or all that a test file imports, by `loads.rs`. In milliseconds. */
export type Load = {
  name: string;
  modules: number;
  transformMs: number;
  bytecodeMs: number;
  evaluateMs: number;
  importedBy?: string;
  parts?: Load[];
};

export type Loads = {
  compileMs: number;
  evaluateMs: number;
  modules: number;
  cached: number;
  slowest: Load[];
  packages: Load[];
  files: Load[];
};

/** One result, and whose it is. */
export type Attempt = { test: Test; result: Result };

/** Attempts by the worker that ran them, in as many lanes as there were workers at once: one that
 * takes the place of another, after a failure or for the next project, goes on in its lane. */
export function lanesOf(tests: Iterable<Test>): Attempt[][] {
  const byWorker = new Map<number, Attempt[]>();
  for (const test of tests)
    for (const result of test.results) {
      if (result.duration < 0 || result.status === 'skipped') continue;
      const runs = byWorker.get(result.worker) ?? [];
      byWorker.set(result.worker, runs);
      runs.push({ test, result });
    }
  const startOf = (runs: Attempt[]) => runs[0]!.result.startTime;
  const endOf = (runs: Attempt[]) =>
    runs.reduce((end, { result }) => Math.max(end, result.startTime + result.duration), 0);
  for (const runs of byWorker.values()) runs.sort((a, b) => a.result.startTime - b.result.startTime);
  const lanes: Attempt[][] = [];
  // Times are whole milliseconds, so the next can seem to begin just before the last is over.
  for (const runs of [...byWorker.values()].sort((a, b) => startOf(a) - startOf(b))) {
    const free = lanes.find(lane => endOf(lane) <= startOf(runs) + 2);
    if (free) free.push(...runs);
    else lanes.push(runs);
  }
  return lanes;
}

export type Counts = Record<Verdict, number> & { total: number };

export function countVerdicts(tests: Iterable<Test>): Counts {
  const counts: Counts = { total: 0, passed: 0, failed: 0, flaky: 0, skipped: 0, running: 0, queued: 0, none: 0 };
  for (const test of tests) {
    counts.total++;
    counts[test.verdict]++;
  }
  return counts;
}
