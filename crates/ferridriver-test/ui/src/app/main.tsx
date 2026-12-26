import { effect, signal } from '@preact/signals';
import { render } from 'preact';

import { Button } from '../parts/button';
import { Icon } from '../parts/icon';
import { counts, selected } from '../shared/browse';
import { Detail, type DetailActions, type OwnTab } from '../shared/detail';
import { duration, plain } from '../shared/format';
import { type Key, listenToKeys } from '../shared/keys';
import { Place } from '../shared/place';
import { Problems } from '../shared/problems';
import type { RowActions } from '../shared/rows';
import { Header, Overlays, Page } from '../shared/shell';
import { Sidebar } from '../shared/sidebar';
import { Controls, Options } from './controls';
import { Feature } from './feature';
import * as app from './state';
import { TraceFrame } from './trace';

const isRunning = () => app.isRunning.value;

const ROWS: RowActions = {
  isRunning,
  run: app.run,
  open: app.openInEditor,
  watchesAll: () => app.watchesAll.value,
  isWatched: app.isWatched,
  watch: app.toggleWatch,
};

const DETAIL: DetailActions = {
  isRunning,
  run: (test, repeat) => app.run([test], repeat ? { repeat } : {}),
  open: app.openInEditor,
  accept: app.acceptSnapshot,
  urlOf: app.fileUrl,
};

const TABS: OwnTab[] = [
  { id: 'trace', title: 'Trace', isFor: () => true, stays: true, view: shown => <TraceFrame {...shown} /> },
  {
    id: 'feature',
    title: 'Feature',
    isFor: test => test.file.endsWith('.feature'),
    view: shown => <Feature {...shown} />,
  },
];

const KEYS: Key[] = [
  {
    keys: ['F5'],
    name: 'F5',
    what: 'Run the tests on show, or with Shift stop the run',
    always: true,
    act: ({ shiftKey }) => {
      if (shiftKey) app.stop();
      else if (!isRunning()) app.runShown();
    },
  },
  { keys: ['F6'], name: 'F6', what: 'Run what failed', always: true, act: () => isRunning() || app.runFailed() },
  {
    keys: ['Enter'],
    name: 'Enter',
    what: 'Run the chosen test',
    act: () => isRunning() || (selected.value && app.run([selected.value])),
  },
  {
    keys: ['w'],
    name: 'w',
    what: 'Watch the chosen test',
    act: () => selected.value && app.toggleWatch([selected.value]),
  },
  {
    keys: ['F10'],
    name: 'F10',
    what: 'Do the next call of a paused test',
    always: true,
    act: () => app.paused.value && app.step(),
  },
  {
    keys: ['F8'],
    name: 'F8',
    what: 'Let a paused test go on',
    always: true,
    act: () => app.paused.value && app.resume(),
  },
];

const now = signal(Date.now());
effect(() => {
  if (!app.isRunning.value) return;
  const timer = setInterval(() => {
    now.value = Date.now();
  }, 100);
  return () => clearInterval(timer);
});

/** How far the run is, or how long the last one took. */
function RunTime() {
  const { queued, running } = counts.value;
  if (app.isRunning.value)
    return (
      <span>
        {queued + running} to go, {duration(Math.max(0, now.value - app.runStarted.value))}
      </span>
    );
  return app.runTook.value === undefined ? null : <span>Ran for {duration(app.runTook.value)}</span>;
}

function Paused() {
  const at = app.paused.value;
  if (!at) return null;
  return (
    <div class="paused" role="alert">
      <Icon name="queued" />
      <strong>Before {at.title}</strong>
      {at.location && <Place location={at.location} open={app.openInEditor} />}
      <span class="space">{at.test}</span>
      <Button look="primary" icon="step" title="Do this call and stop at the next (F10)" onClick={app.step}>
        Step
      </Button>
      <Button icon="play" title="Let the test go on (F8)" onClick={app.resume}>
        Resume
      </Button>
    </div>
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

const STATUS: Record<app.Status, string | undefined> = {
  connecting: 'Connecting…',
  listing: 'Looking for tests…',
  gone: 'Not connected',
  ready: undefined,
};

function Tests() {
  const status = app.status.value;
  const empty = 'Files that the config names show up here once they have tests.';
  return (
    <Sidebar
      controls={<Controls />}
      status={STATUS[status]}
      does={ROWS}
      empty={status === 'ready' ? empty : undefined}
    />
  );
}

const Gone = () => (
  <div class="gone" role="alert">
    The test server is gone. This page goes on once it is back.
  </div>
);

const App = () => (
  <>
    <Header title="ferridriver">
      <RunTime />
      <Options />
    </Header>
    {app.status.value === 'gone' && <Gone />}
    <Paused />
    <Page
      sidebar={<Tests />}
      before={<Problems errors={app.loadErrors.value} open={app.openInEditor} onClose={app.forgetErrors} />}
      detail={<Detail does={DETAIL} own={TABS} />}
      after={<Terminal />}
    />
    <Overlays keys={KEYS} />
  </>
);

effect(() => {
  const { failed } = counts.value;
  document.title = failed ? `(${failed}) ferridriver` : 'ferridriver';
});

listenToKeys(KEYS);
render(<App />, document.getElementById('app')!);
