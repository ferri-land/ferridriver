import { effect, signal } from '@preact/signals';
import { render } from 'preact';
import { Icon, IconButton } from '../shared/basics';
import { counts, selected, view } from '../shared/browse';
import { Detail, type DetailActions, type OwnTab } from '../shared/detail';
import { Errors } from '../shared/details';
import { baseName, duration, plain, plural } from '../shared/format';
import { Board, Header, type Key, Overlays, listenToKeys } from '../shared/shell';
import { type RowActions, Sidebar } from '../shared/sidebar';
import { Controls } from './controls';
import { Feature } from './feature';
import * as app from './state';
import { TraceFrame } from './trace';

const now = signal(Date.now());
effect(() => {
  if (!app.isRunning.value) return;
  const timer = setInterval(() => (now.value = Date.now()), 100);
  return () => clearInterval(timer);
});

const isRunning = () => app.isRunning.value;

const ROWS: RowActions = {
  isRunning,
  run: tests => void app.run(tests),
  open: app.openInEditor,
  isWatched: test => app.watched.value.has(test.id),
  watch: app.toggleWatch,
};

const DETAIL: DetailActions = {
  isRunning,
  run: (test, times) => void app.run([test], times ? { repeat: times } : {}),
  open: app.openInEditor,
  accept: (test, snapshot) => void app.acceptSnapshot(test, snapshot),
  urlOf: app.fileUrl,
};

const TABS: OwnTab[] = [
  { id: 'trace', title: 'Trace', isFor: () => true, stays: true, view: shown => <TraceFrame {...shown} /> },
  { id: 'feature', title: 'Feature', isFor: test => test.file.endsWith('.feature'), view: shown => <Feature {...shown} /> },
];

const KEYS: Key[] = [
  { keys: ['F5'], name: 'F5', what: 'Run the tests on show, or with Shift stop the run', always: true, act: ({ shiftKey }) => (shiftKey ? app.stop() : isRunning() || app.runShown()) },
  { keys: ['F6'], name: 'F6', what: 'Run what failed', always: true, act: () => isRunning() || app.runFailed() },
  { keys: ['Enter'], name: 'Enter', what: 'Run the chosen test', act: () => isRunning() || (selected.value && app.run([selected.value])) },
  { keys: ['w'], name: 'w', what: 'Watch the chosen test', act: () => selected.value && app.toggleWatch([selected.value]) },
  { keys: ['F10'], name: 'F10', what: 'Do the next call of a paused test', always: true, act: () => app.paused.value && app.step() },
  { keys: ['F8'], name: 'F8', what: 'Let a paused test go on', always: true, act: () => app.paused.value && app.resume() },
];

function Going() {
  if (!app.isRunning.value) return null;
  const { queued, running } = counts.value;
  return (
    <span>
      {queued + running} to go, {duration(Math.max(0, now.value - app.runStarted.value))}
    </span>
  );
}

function Paused() {
  const at = app.paused.value;
  if (!at) return null;
  return (
    <div class="paused" role="alert">
      <Icon name="queued" />
      <strong>Before {at.title}</strong>
      {at.location && (
        <button type="button" class="place" onClick={() => app.openInEditor(at.location!)}>
          {baseName(at.location.file)}:{at.location.line}
        </button>
      )}
      <span class="space">{at.test}</span>
      <button type="button" class="button primary" title="Do this call and stop at the next (F10)" onClick={app.step}>
        <Icon name="step" /> Step
      </button>
      <button type="button" class="button" title="Let the test go on (F8)" onClick={app.resume}>
        <Icon name="play" /> Resume
      </button>
    </div>
  );
}

function Problems() {
  const errors = app.loadErrors.value;
  if (!errors.length) return null;
  return (
    <section class="problems" role="alert">
      <header>
        <strong>What went wrong outside of the tests</strong>
        <IconButton name="close" title="Close" onClick={() => (app.loadErrors.value = [])} />
      </header>
      <Errors errors={errors} open={app.openInEditor} />
    </section>
  );
}

function Terminal() {
  const text = plain(app.terminal.value);
  if (!text) return null;
  return (
    <details class="terminal">
      <summary>Runner output</summary>
      <pre>{text}</pre>
    </details>
  );
}

function App() {
  const status = app.status.value;
  const said = { connecting: 'Connecting…', listing: 'Looking for tests…', gone: 'Not connected', ready: plural(counts.value.total, 'test') };
  return (
    <>
      <Header title="ferridriver">
        <Going />
      </Header>
      {status === 'gone' && <div class="gone" role="alert">The test server is gone. This page goes on once it is back.</div>}
      <Paused />
      <div class="body">
        <Sidebar controls={<Controls />} footer={said[status]} does={ROWS} empty={status === 'ready' ? 'Files that the config names show up here once they have tests.' : undefined} />
        <div class="content">
          <Problems />
          {view.value === 'tests' ? <Detail does={DETAIL} own={TABS} /> : <Board />}
          <Terminal />
        </div>
      </div>
      <Overlays keys={KEYS} />
    </>
  );
}

effect(() => {
  const { failed } = counts.value;
  document.title = failed ? `(${failed}) ferridriver` : 'ferridriver';
});

listenToKeys(KEYS);
render(<App />, document.getElementById('app')!);
