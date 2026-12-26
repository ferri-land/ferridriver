// What UI mode does beside showing tests: it lists and runs them, by the test server.

import { batch, signal } from '@preact/signals';
import { Connection, type ServerEvent } from '../connection';
import type { Attachment, Test } from '../model';
import { browse, loads, redraw, relisted, projects, sort, keep, toggled, tree, verdicts } from '../shared/browse';
import { TestModel, type TeleEvent } from '../tele';

const query = new URLSearchParams(location.search);
export const viewerOrigin = `${location.protocol}//${location.hostname}:${query.get('viewer')}`;
export const fileUrl = (path: string) => `/file?path=${encodeURIComponent(path)}`;

const urlOf = (attachment: Attachment & { base64?: string }) =>
  attachment.path
    ? fileUrl(attachment.path)
    : attachment.base64 && `data:${attachment.contentType};base64,${attachment.base64}`;

export const model = new TestModel(attachment => urlOf(attachment) || undefined);
browse({
  tests: model.tests,
  projects: () => model.config.projects.map(project => project.name),
  root: () => model.config.rootDir,
});

keep('sort', sort);
keep('projects', projects);

export const options = {
  headed: keep('headed', signal(false)),
  oneWorker: keep('one-worker', signal(false)),
  stopOnFailure: keep('stop-on-failure', signal(false)),
  pause: signal(false),
  updateSnapshots: keep('update-snapshots', signal<'default' | 'none' | 'missing' | 'changed' | 'all'>('default')),
  repeat: signal(1),
};

export const status = signal<'connecting' | 'listing' | 'ready' | 'gone'>('connecting');
export const isRunning = signal(false);
export const runStarted = signal(0);
export const loadErrors = signal(model.errors);
/** What the runner printed, outside of any test. */
export const terminal = signal('');

export const watched = signal<ReadonlySet<string>>(new Set());
export const watchesAll = keep('watch-all', signal(false));

let isDue = false;

/** Draw what the model has come to, in the next frame. */
function schedule() {
  if (isDue) return;
  isDue = true;
  // Not only a frame: a page in the background gets none.
  const frame = requestAnimationFrame(flush);
  const timer = setTimeout(flush, 250);
  function flush() {
    if (!isDue) return;
    isDue = false;
    cancelAnimationFrame(frame);
    clearTimeout(timer);
    const changed = model.takeChanged();
    redraw(changed);
  }
}

/** Look again which tests a filter or an order that goes by results lets through. */
const refilter = () => {
  if (verdicts.peek().size || sort.peek() === 'slowest' || sort.peek() === 'failed') relisted();
};

// ── The server ──

const socket = new URL(`/${query.get('ws')}`, location.href);
socket.protocol = socket.protocol.replace('http', 'ws');

const server = new Connection(socket.href, { event: hear, open: begin, closed: () => (status.value = 'gone') });

function hear({ method, params }: ServerEvent) {
  switch (method) {
    case 'report':
      if (params.method === 'onError') loadErrors.value = [...loadErrors.value, params.params.error];
      model.receive(params);
      return schedule();
    case 'stdio':
      terminal.value += params.text ?? atob(params.buffer);
      return;
    case 'resultsCleared':
      model.clearResults();
      relisted();
      return schedule();
    case 'testFilesChanged':
      return void relist(params.testFiles);
    case 'testPaused':
      paused.value = params.at ?? undefined;
      return;
  }
}

async function begin() {
  await server.call('initialize', { interceptStdio: true, watchTestDirs: true });
  await list();
  const { report } = await server.call('results');
  for (const event of report) model.receive(event);
  relisted();
  schedule();
}

async function list() {
  status.value = 'listing';
  try {
    const { report } = await server.call('listTests');
    model.list(report as TeleEvent[]);
  } finally {
    batch(() => {
      status.value = 'ready';
      loadErrors.value = model.errors;
      loads.value = model.loads;
      relisted();
    });
    schedule();
  }
}

/** Files have changed: find the tests again, and run those that are watched. */
async function relist(files: string[]) {
  await list();
  const changed = new Set(files);
  const holders = new Set([...model.tests.values()].map(test => test.file));
  // Any test may use what holds none: steps, page objects, the sources of a Rust crate.
  const isShared = files.some(file => !holders.has(file));
  const due = [...model.tests.values()].filter(test => isWatched(test) && (isShared || changed.has(test.file)));
  if (due.length) await run(due);
}

export const isWatched = (test: Test) => watchesAll.value || watched.value.has(test.id);

// ── Running ──

let backlog: Promise<void> = Promise.resolve();

/** Run `tests` once what runs now is over. */
export function run(tests: Iterable<Test>, given: { repeat?: number; updateSnapshots?: string } = {}) {
  const chosen = [...tests];
  if (!chosen.length) return backlog;
  backlog = backlog.then(() => runNow(chosen, given)).catch(error => {
    loadErrors.value = [...loadErrors.value, { message: String(error.message ?? error) }];
  });
  return backlog;
}

async function runNow(tests: Test[], given: { repeat?: number; updateSnapshots?: string }) {
  model.queue(tests.map(test => test.id));
  batch(() => {
    isRunning.value = true;
    runStarted.value = Date.now();
    loadErrors.value = [];
    terminal.value = '';
  });
  schedule();
  try {
    const { error } = await server.call('runTests', {
      testIds: tests.map(test => test.id),
      projects: [...new Set(tests.map(test => test.project))].filter(Boolean),
      headed: options.headed.value,
      trace: 'on',
      repeatEach: given.repeat ?? options.repeat.value,
      updateSnapshots: given.updateSnapshots ?? options.updateSnapshots.value,
      ...(options.oneWorker.value && { workers: 1 }),
      ...(options.stopOnFailure.value && { maxFailures: 1 }),
      ...(options.pause.value && { pauseAtStart: true, workers: 1 }),
    });
    if (error) throw new Error(error);
  } finally {
    model.endRun();
    batch(() => {
      isRunning.value = false;
      paused.value = undefined;
      refilter();
    });
    schedule();
  }
}

export const runShown = () => run(tree.peek().tests());
export const runFailed = () => run([...model.tests.values()].filter(test => test.verdict === 'failed' || test.verdict === 'flaky'));
export const stop = () => server.call('stopTests');
export const clearResults = () => server.call('clearResults');
export const openInEditor = (location: { file: string; line: number; column?: number }) => server.call('open', { location });

/** Make what the last result shows the baseline of `snapshot`, and look whether that holds. */
export async function acceptSnapshot(test: Test, snapshot: { name: string; snapshot_path: string; actual?: string }) {
  const { attachments } = test.results.at(-1)!;
  const actual = attachments.find(attachment => attachment.name === snapshot.actual)?.path;
  if (!actual) return;
  await server.call('acceptSnapshot', { actual, snapshot: snapshot.snapshot_path });
  await run([test], { repeat: 1, updateSnapshots: 'none' });
}

// ── A test that stands still ──

export type PausedAt = { test: string; title: string; location?: { file: string; line: number } };
export const paused = signal<PausedAt | undefined>(undefined);
export const step = () => server.call('stepTest');
export const resume = () => {
  paused.value = undefined;
  return server.call('resumeTest');
};

export function toggleWatch(tests: Iterable<Test>) {
  const ids = [...tests].map(test => test.id);
  watched.value = toggled(watched.value, ids, !ids.every(id => watched.value.has(id)));
}

