import type { Signal } from '@preact/signals';

import { Button } from '../parts/button';
import { Checkbox, type Option, Select } from '../parts/choice';
import { Menu } from '../parts/menu';
import * as at from '../shared/browse';
import { Setting, SORTS, THEMES } from '../shared/settings';
import type { SnapshotUpdate } from '../wire';
import * as app from './state';

type SwitchProps = { of: Signal<boolean>; hint?: string; children: string };

const Switch = ({ of, children, ...rest }: SwitchProps) => (
  <Checkbox
    isOn={of.value}
    onChange={isOn => {
      of.value = isOn;
    }}
    {...rest}
  >
    {children}
  </Checkbox>
);

type PickOneProps<Value extends string> = { name: string; of: Signal<Value>; options: Option<Value>[] };

const PickOne = <Value extends string>({ name, of, options }: PickOneProps<Value>) => (
  <Setting name={name}>
    <Select
      label={name}
      value={of.value}
      options={options}
      onChange={value => {
        of.value = value;
      }}
    />
  </Setting>
);

const MOST_REPEATS = 1000;

const Repeats = () => (
  <Setting name="Times each test runs">
    <input
      type="number"
      aria-label="Times each test runs"
      min={1}
      max={MOST_REPEATS}
      value={app.options.repeat.value}
      onChange={({ currentTarget }) => {
        app.options.repeat.value = Math.min(MOST_REPEATS, Math.max(1, currentTarget.valueAsNumber || 1));
      }}
    />
  </Setting>
);

const UPDATES: Option<SnapshotUpdate>[] = [
  { value: 'default', title: 'As the config says' },
  { value: 'none', title: 'Compare only' },
  { value: 'missing', title: 'Write what is missing' },
  { value: 'changed', title: 'Rewrite what differs' },
  { value: 'all', title: 'Rewrite all' },
];

/** How to run, and what the page looks like. */
export const Options = () => (
  <Menu label="Options" icon="gear" look="quiet" isChanged={app.runsDifferently.value}>
    <h2>How to run</h2>
    <Switch of={app.options.headed}>Show the browser</Switch>
    <Switch of={app.options.oneWorker}>One test at a time</Switch>
    <Switch of={app.options.stopOnFailure}>Stop at the first failure</Switch>
    <Switch of={app.options.pause} hint="Hold each test before every call, to go through it step by step">
      Pause at each call
    </Switch>
    <Repeats />
    <PickOne name="Snapshots" of={app.options.updateSnapshots} options={UPDATES} />
    <h2>The page</h2>
    <PickOne name="Order" of={at.sort} options={SORTS} />
    <PickOne name="Theme" of={at.theme} options={THEMES} />
    <div class="menu-actions">
      <Button onClick={() => at.setAllCollapsed(true)}>Fold all</Button>
      <Button onClick={() => at.setAllCollapsed(false)}>Unfold all</Button>
      <Button disabled={app.isRunning.value} onClick={app.clearResults}>
        Clear results
      </Button>
    </div>
  </Menu>
);

const RunButton = () => (
  <Button
    look="primary"
    icon="play"
    title="Run the tests on show (F5)"
    disabled={!at.counts.value.total}
    onClick={app.runShown}
  >
    {at.isFiltered.value ? 'Run shown' : 'Run all'}
  </Button>
);

const StopButton = () => (
  <Button look="danger" icon="stop" title="Stop the run (Shift+F5)" onClick={app.stop}>
    Stop
  </Button>
);

export function Controls() {
  const { failed, flaky } = at.counts.value;
  const isRunning = app.isRunning.value;
  return (
    <div class="controls">
      {isRunning ? <StopButton /> : <RunButton />}
      {!isRunning && failed + flaky > 0 && (
        <Button icon="retry" title="Run what failed (F6)" onClick={app.runFailed}>
          Run failed
        </Button>
      )}
      <span class="space" />
      <Button
        look="quiet"
        icon="eye"
        title="Run tests when their file changes"
        aria-pressed={app.watchesAll.value}
        onClick={() => {
          app.watchesAll.value = !app.watchesAll.value;
        }}
      >
        Watch
      </Button>
    </div>
  );
}
