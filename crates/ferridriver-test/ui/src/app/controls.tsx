import { Icon, IconButton } from '../shared/basics';
import * as at from '../shared/browse';
import type { Sort } from '../tree';
import * as app from './state';

export function Controls() {
  const isRunning = app.isRunning.value;
  const counts = at.counts.value;
  const failed = counts.failed + counts.flaky;
  const isNarrow = !!at.filterText.value || !!at.verdicts.value.size || !!at.projects.value.length;
  return (
    <div class="controls">
      {isRunning ? (
        <button type="button" class="button danger" title="Stop the run (Shift+F5)" onClick={app.stop}>
          <Icon name="stop" /> Stop
        </button>
      ) : (
        <button type="button" class="button primary" title="Run the tests on show (F5)" disabled={!counts.total} onClick={app.runShown}>
          <Icon name="play" /> {isNarrow ? 'Run shown' : 'Run all'}
        </button>
      )}
      <button type="button" class="button" disabled={isRunning || !failed} title="Run what failed (F6)" onClick={app.runFailed}>
        <Icon name="retry" /> Failed{!!failed && ` (${failed})`}
      </button>
      <span class="space" />
      <IconButton name="eye" title="Run tests when their file changes" on={app.watchesAll.value} onClick={() => (app.watchesAll.value = !app.watchesAll.value)} />
      <Options />
    </div>
  );
}

const Check = ({ value, children, hint }: { value: { value: boolean }; children: string; hint?: string }) => (
  <label title={hint}>
    <input type="checkbox" checked={value.value} onChange={event => (value.value = event.currentTarget.checked)} />
    {children}
  </label>
);

function Options() {
  const { options } = app;
  const isChanged = options.headed.value || options.oneWorker.value || options.stopOnFailure.value || options.pause.value || options.repeat.value > 1 || options.updateSnapshots.value !== 'default';
  return (
    <>
      <button type="button" class={`icon-button ${isChanged ? 'marked' : ''}`} popovertarget="options" title="How to run" aria-label="How to run">
        <Icon name="gear" />
      </button>
      <div id="options" popover="auto" class="menu">
        <h2>How to run</h2>
        <Check value={options.headed}>Show the browser</Check>
        <Check value={options.oneWorker}>One test at a time</Check>
        <Check value={options.stopOnFailure}>Stop at the first failure</Check>
        <Check value={options.pause} hint="Hold each test before every call, to go through it step by step">
          Pause at each call
        </Check>
        <label>
          Times each test runs
          <input type="number" min={1} max={1000} value={options.repeat.value} onChange={event => (options.repeat.value = Math.min(1000, Math.max(1, event.currentTarget.valueAsNumber || 1)))} />
        </label>
        <label>
          Snapshots
          <select value={options.updateSnapshots.value} onChange={event => (options.updateSnapshots.value = event.currentTarget.value as typeof options.updateSnapshots.value)}>
            <option value="default">As the config says</option>
            <option value="none">Compare only</option>
            <option value="missing">Write what is missing</option>
            <option value="changed">Rewrite what differs</option>
            <option value="all">Rewrite all</option>
          </select>
        </label>
        <h2>The page</h2>
        <label>
          Order
          <select value={at.sort.value} onChange={event => (at.sort.value = event.currentTarget.value as Sort)}>
            <option value="order">As written</option>
            <option value="failed">Failed first</option>
            <option value="slowest">Slowest first</option>
            <option value="name">By name</option>
          </select>
        </label>
        <label>
          Theme
          <select value={at.theme.value} onChange={event => (at.theme.value = event.currentTarget.value as at.Theme)}>
            <option value="system">As the system</option>
            <option value="light">Light</option>
            <option value="dark">Dark</option>
          </select>
        </label>
        <div class="menu-actions">
          <button type="button" class="button" onClick={() => at.setAllCollapsed(true)}>
            Fold all
          </button>
          <button type="button" class="button" onClick={() => at.setAllCollapsed(false)}>
            Unfold all
          </button>
          <button type="button" class="button" disabled={app.isRunning.value} onClick={app.clearResults}>
            Clear results
          </button>
        </div>
      </div>
    </>
  );
}
