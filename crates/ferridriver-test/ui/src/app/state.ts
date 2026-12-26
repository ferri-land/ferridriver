// What UI mode does beside showing tests: it lists and runs them, by the test server.

import { batch, computed, signal } from '@preact/signals';

import { Connection } from '../connection';
import type { Location, Snapshot, Test } from '../model';
import {
  browse,
  loads,
  projects,
  redraw,
  relisted,
  selectedId,
  selectOne,
  sort,
  toggled,
  tree,
  verdicts,
  view,
} from '../shared/browse';
import { keep } from '../storage';
import { TestModel } from '../tele';
import type { PausedAt, RunRequest, ServerEvent, SnapshotUpdate, WireAttachment } from '../wire';

const query = new URLSearchParams(location.search);
export const viewerOrigin = `${location.protocol}//${location.hostname}:${query.get('viewer')}`;
export const fileUrl = (path: string) => `/file?path=${encodeURIComponent(path)}`;

function urlOf({ path, base64, contentType }: WireAttachment) {
  if (path) return fileUrl(path);
  return base64 && `data:${contentType};base64,${base64}`;
}

export const model = new TestModel(urlOf);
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
  updateSnapshots: keep('update-snapshots', signal<SnapshotUpdate>('default')),
  repeat: signal(1),
};

/** Whether anything in the options changes how tests run. */
export const runsDifferently = computed(() => {
  const { headed, oneWorker, stopOnFailure, pause, repeat, updateSnapshots } = options;
  const isSwitched = [headed, oneWorker, stopOnFailure, pause].some(option => option.value);
  return isSwitched || repeat.value > 1 || updateSnapshots.value !== 'default';
});

export type Status = 'connecting' | 'listing' | 'ready' | 'gone';

export const status = signal<Status>('connecting');
export const isRunning = signal(false);
export const runStarted = signal(0);
export const runTook = signal<number | undefined>(undefined);
export const loadErrors = signal(model.errors);
export const forgetErrors = () => {
  loadErrors.value = [];
};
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

const server = new Connection(socket.href, {
  event: hear,
  open: () => attempt(begin()),
  closed: () => (status.value = 'gone'),
});

function hear({ method, params }: ServerEvent) {
  switch (method) {
    case 'report':
      if (params.method === 'onError') loadErrors.value = [...loadErrors.value, params.params.error];
      model.receive(params);
      return schedule();
    case 'stdio':
      terminal.value += params.text ?? atob(params.buffer ?? '');
      return;
    case 'resultsCleared':
      model.clearResults();
      runTook.value = undefined;
      relisted();
      return schedule();
    case 'testFilesChanged':
      return attempt(relist(params.testFiles));
    case 'testPaused':
      paused.value = params.at ?? undefined;
      return;
  }
}

async function begin() {
  await server.call('initialize', { interceptStdio: true, watchTestDirs: true });
  await list();
  const { report } = await server.call('results', {});
  for (const event of report) model.receive(event);
  relisted();
  schedule();
}

async function list() {
  status.value = 'listing';
  try {
    const { report } = await server.call('listTests', {});
    model.list(report);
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
  const due = [...model.tests.values()].filter(
    test => (watchesAll.value || isWatched(test)) && (isShared || changed.has(test.file)),
  );
  run(due);
}

export const isWatched = (test: Test) => watched.value.has(test.id);

// ── Running ──

const tell = (error: unknown) => {
  const message = error instanceof Error ? error.message : String(error);
  loadErrors.value = [...loadErrors.value, { message }];
};

/** Have the page say so if `call` fails. */
function attempt(call: Promise<unknown>) {
  call.catch(tell);
}

let backlog: Promise<void> = Promise.resolve();

/** What a run is given in place of the options. */
type Given = { repeat?: number; updateSnapshots?: SnapshotUpdate };

/** Run `tests` once what runs now is over. */
export function run(tests: Iterable<Test>, given: Given = {}) {
  const chosen = [...tests];
  if (chosen.length) backlog = backlog.then(() => runNow(chosen, given)).catch(tell);
}

function requestFor(tests: Test[], given: Given): RunRequest {
  return {
    testIds: tests.map(test => test.id),
    projects: [...new Set(tests.map(test => test.project))].filter(Boolean),
    headed: options.headed.value,
    trace: 'on',
    repeatEach: given.repeat ?? options.repeat.value,
    updateSnapshots: given.updateSnapshots ?? options.updateSnapshots.value,
    ...(options.oneWorker.value && { workers: 1 }),
    ...(options.stopOnFailure.value && { maxFailures: 1 }),
    ...(options.pause.value && { pauseAtStart: true, workers: 1 }),
  };
}

/** Where nothing is chosen, show what failed. */
function showFailure() {
  if (selectedId.peek() || view.peek() !== 'tests') return;
  selectOne([...tree.peek().tests()].find(test => test.verdict === 'failed'));
}

async function runNow(tests: Test[], given: Given) {
  model.queue(tests.map(test => test.id));
  batch(() => {
    isRunning.value = true;
    runStarted.value = Date.now();
    loadErrors.value = [];
    terminal.value = '';
  });
  schedule();
  try {
    const { error } = await server.call('runTests', requestFor(tests, given));
    if (error) throw new Error(error);
  } finally {
    model.endRun();
    batch(() => {
      isRunning.value = false;
      runTook.value = Date.now() - runStarted.peek();
      paused.value = undefined;
      refilter();
    });
    schedule();
    showFailure();
  }
}

export const runShown = () => run(tree.peek().tests());
export const runFailed = () =>
  run([...model.tests.values()].filter(test => test.verdict === 'failed' || test.verdict === 'flaky'));
export const stop = () => attempt(server.call('stopTests', {}));
export const clearResults = () => attempt(server.call('clearResults', {}));
export const openInEditor = (location: Location) => attempt(server.call('open', { location }));

/** Make what the last result shows the baseline of `snapshot`, and look whether that holds. */
export function acceptSnapshot(test: Test, snapshot: Snapshot) {
  const attachments = test.results.at(-1)?.attachments ?? [];
  const actual = attachments.find(attachment => attachment.name === snapshot.actual)?.path;
  if (!actual) return;
  const accepted = server.call('acceptSnapshot', { actual, snapshot: snapshot.snapshot_path });
  attempt(accepted.then(() => run([test], { repeat: 1, updateSnapshots: 'none' })));
}

// ── A test that stands still ──

export const paused = signal<PausedAt | undefined>(undefined);
export const step = () => attempt(server.call('stepTest', {}));
export const resume = () => {
  paused.value = undefined;
  attempt(server.call('resumeTest', {}));
};

export function toggleWatch(tests: Iterable<Test>) {
  const ids = [...tests].map(test => test.id);
  watched.value = toggled(watched.value, ids, !ids.every(id => watched.value.has(id)));
}
