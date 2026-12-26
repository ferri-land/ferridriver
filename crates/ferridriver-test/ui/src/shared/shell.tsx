// What stands around the tests on every page: the views, how far a run is, and what lies over it.

import { effect } from '@preact/signals';
import type { ComponentChildren } from 'preact';

import { follow } from '../follow';
import type { Result, Test, Verdict } from '../model';
import { type Option, Segments } from '../parts/choice';
import { Empty } from '../parts/empty';
import { Tooltip, tooltip } from '../parts/tooltip';
import { verdictClass } from '../parts/verdict';
import { counts, loads, selectOne, theme, ticked, tree, type View, view } from './browse';
import { chosenResult } from './detail';
import { Imports } from './imports';
import { Help, type Key } from './keys';
import { Lightbox } from './snapshots';
import { Speedboard } from './speedboard';
import { Timeline } from './timeline';

const VIEWS: Option<View>[] = [
  { value: 'tests', title: 'Tests', hint: 'Tests (1)' },
  { value: 'speedboard', title: 'Speedboard', hint: 'The slowest tests (2)' },
  { value: 'timeline', title: 'Timeline', hint: 'What each worker ran (3)' },
  { value: 'imports', title: 'Imports', hint: 'What the test files take to load (4)' },
];

const PROGRESS: Verdict[] = ['failed', 'flaky', 'passed', 'skipped', 'running'];

function Progress() {
  const { value } = counts;
  const parts = PROGRESS.filter(verdict => value[verdict]);
  const label = parts.map(verdict => `${value[verdict]} ${verdict}`).join(', ') || 'Nothing has run';
  return (
    <div class="progress-bar" role="img" aria-label={label} title={label}>
      {parts.map(verdict => (
        <span key={verdict} class={verdictClass(verdict)} style={{ flexGrow: value[verdict] }} />
      ))}
      <span style={{ flexGrow: value.none + value.queued }} />
    </div>
  );
}

const Logo = () => (
  <svg viewBox="0 0 16 16" aria-hidden="true">
    <circle cx="8" cy="8" r="6.2" fill="none" stroke="currentColor" stroke-width="1.6" />
    <circle cx="8" cy="8" r="2.2" fill="currentColor" />
  </svg>
);

type HeaderProps = {
  title: string;
  /** What to say of the run beside how far it is. */
  children?: ComponentChildren;
};

export const Header = ({ title, children }: HeaderProps) => (
  <header class="top">
    <span class="brand">
      <Logo />
      <span>{title}</span>
    </span>
    <Segments
      label="Views"
      value={view.value}
      options={VIEWS.filter(({ value }) => value !== 'imports' || loads.value)}
      onChange={chosen => {
        view.value = chosen;
      }}
    />
    <span class="space" />
    <Progress />
    <div class="top-end" role="status">
      {children}
    </div>
  </header>
);

function showResult(test: Test, result?: Result) {
  selectOne(test);
  chosenResult.value = result?.id;
}

/** The view that is chosen, unless that is of the tests: over those that are not filtered out. */
export function Board() {
  follow(ticked);
  if (view.value === 'imports')
    return loads.value ? <Imports loads={loads.value} /> : <Empty title="No specs were loaded" />;
  const tests = [...tree.value.tests()];
  if (!tests.length) return <Empty title="No test matches" />;
  return view.value === 'timeline' ? (
    <Timeline tests={tests} onSelect={showResult} />
  ) : (
    <Speedboard tests={tests} onSelect={showResult} />
  );
}

type PageProps = {
  sidebar: ComponentChildren;
  /** What is above and below the view. */
  before?: ComponentChildren;
  after?: ComponentChildren;
  detail: ComponentChildren;
};

/** The view that is chosen, beside the tests that it is of. */
export const Page = ({ sidebar, before, after, detail }: PageProps) => (
  <div class="body">
    {view.value !== 'imports' && sidebar}
    <div class="content">
      {before}
      {view.value === 'tests' ? (
        detail
      ) : (
        <main class="wide">
          <Board />
        </main>
      )}
      {after}
    </div>
  </div>
);

type OverlaysProps = { keys: Key[] };

/** What lies over a page. */
export const Overlays = ({ keys }: OverlaysProps) => (
  <>
    <Lightbox />
    <Help own={keys} />
    <Tooltip />
  </>
);

effect(() => {
  document.documentElement.dataset.theme = theme.value;
});
effect(() => {
  follow(view);
  tooltip.value = undefined;
});
