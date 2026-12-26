// What stands around the tests on every page: the views, how many came to what, and the keys.

import { effect } from '@preact/signals';
import type { ComponentChildren } from 'preact';
import type { Test } from '../model';
import { Empty, Tooltip, tooltip } from './basics';
import { Imports, Speedboard, Timeline } from './boards';
import { type View, counts, loads, move, select, theme, ticked, tree, view } from './browse';
import { chosenResult } from './detail';
import { Lightbox } from './images';

const VIEWS: [View, string][] = [
  ['tests', 'Tests'],
  ['speedboard', 'Speedboard'],
  ['timeline', 'Timeline'],
  ['imports', 'Imports'],
];

export function Header({ title, children }: { title: string; children?: ComponentChildren }) {
  return (
    <header class="top">
      <span class="brand">
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <circle cx="8" cy="8" r="6.200" fill="none" stroke="currentColor" stroke-width="1.600" />
          <circle cx="8" cy="8" r="2.200" fill="currentColor" />
        </svg>
        <span>{title}</span>
      </span>
      <nav class="segments" aria-label="Views">
        {VIEWS.filter(([id]) => id !== 'imports' || loads.value).map(([id, title], at) => (
          <button type="button" key={id} aria-pressed={view.value === id} title={`${title} (${at + 1})`} onClick={() => (view.value = id)}>
            {title}
          </button>
        ))}
      </nav>
      <Progress>{children}</Progress>
    </header>
  );
}

function Progress({ children }: { children: ComponentChildren }) {
  const { value } = counts;
  const parts = (['failed', 'flaky', 'passed', 'skipped', 'running'] as const).filter(verdict => value[verdict]);
  return (
    <div class="progress" role="status">
      <div class="progress-bar" aria-hidden>
        {parts.map(verdict => (
          <span key={verdict} class={`verdict-${verdict}`} style={{ flexGrow: value[verdict] }} />
        ))}
        <span style={{ flexGrow: value.none + value.queued }} />
      </div>
      <span class="progress-text">
        {!!value.failed && <b class="verdict-failed">{value.failed} failed</b>}
        {!!value.flaky && <b class="verdict-flaky">{value.flaky} flaky</b>}
        {!!value.passed && <b class="verdict-passed">{value.passed} passed</b>}
        {!!value.skipped && <span>{value.skipped} skipped</span>}
        {children}
      </span>
    </div>
  );
}

/** The board that is chosen, over the tests that are not filtered out. */
export function Board() {
  ticked.value;
  if (view.value === 'imports') return <main class="wide">{loads.value ? <Imports loads={loads.value} /> : <Empty title="Nothing was loaded" />}</main>;
  const Shown = view.value === 'speedboard' ? Speedboard : Timeline;
  const tests: Test[] = [...tree.value.tests()];
  if (!tests.length) return <Empty title="No test matches" />;
  return (
    <main class="wide">
      <Shown
        tests={tests}
        onSelect={(test, result) => {
          select(test);
          chosenResult.value = result?.id;
        }}
      />
    </main>
  );
}

export type Key = {
  /** As `KeyboardEvent.key` has them. */
  keys: string[];
  /** As the list shows them. */
  name: string;
  what: string;
  /** Also while a field has the focus. */
  always?: boolean;
  act: (event: KeyboardEvent) => void;
};

const KEYS: Key[] = [
  { keys: ['j', 'ArrowDown'], name: 'j, ↓', what: 'Next test', act: () => move(1) },
  { keys: ['k', 'ArrowUp'], name: 'k, ↑', what: 'Previous test', act: () => move(-1) },
  { keys: ['n'], name: 'n', what: 'Next failure', act: () => move(1, 'failed') },
  { keys: ['N'], name: 'N', what: 'Previous failure', act: () => move(-1, 'failed') },
  { keys: ['/'], name: '/', what: 'Filter', act: () => document.getElementById('filter')?.focus() },
  { keys: ['1', '2', '3', '4'], name: '1 2 3 4', what: 'Tests, Speedboard, Timeline, Imports', act: ({ key }) => (view.value = VIEWS[Number(key) - 1]![0]) },
  { keys: ['?'], name: '?', what: 'This list', act: () => document.querySelector<HTMLDialogElement>('#help')?.showModal() },
];

/** Have the keys of every page, and `own`, do what they say. */
export function listenToKeys(own: Key[]) {
  addEventListener('keydown', event => {
    const target = event.target as HTMLElement;
    const isTyping = /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName);
    if (event.key === 'Escape' && isTyping) return target.blur();
    if (document.querySelector('dialog[open]') || event.metaKey || event.ctrlKey || event.altKey) return;
    const found = [...own, ...KEYS].find(({ keys, always }) => keys.includes(event.key) && (always || !isTyping));
    // Enter on a button presses it.
    if (!found || (event.key === 'Enter' && target.tagName === 'BUTTON')) return;
    event.preventDefault();
    found.act(event);
  });
}

const Help = ({ own }: { own: Key[] }) => (
  <dialog id="help" class="help" aria-label="Keys">
    <h2>Keys</h2>
    <dl>
      {[...own, ...KEYS].map(({ name, what }) => (
        <div key={name}>
          <dt>
            <kbd>{name}</kbd>
          </dt>
          <dd>{what}</dd>
        </div>
      ))}
    </dl>
  </dialog>
);

/** What lies over a page. */
export const Overlays = ({ keys }: { keys: Key[] }) => (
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
  view.value;
  tooltip.value = undefined;
});
