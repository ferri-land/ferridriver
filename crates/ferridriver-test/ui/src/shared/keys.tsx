// The keys of a page, and the list that says what they do.

import { loads, move, type View, view } from './browse';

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

const VIEW_KEYS: Record<string, View> = { '1': 'tests', '2': 'speedboard', '3': 'timeline', '4': 'imports' };

const HELP = 'help';

const showHelp = () => document.querySelector<HTMLDialogElement>(`#${HELP}`)?.showModal();

const KEYS: Key[] = [
  { keys: ['j', 'ArrowDown'], name: 'j, ↓', what: 'Next test', act: () => move(1) },
  { keys: ['k', 'ArrowUp'], name: 'k, ↑', what: 'Previous test', act: () => move(-1) },
  { keys: ['n'], name: 'n', what: 'Next failure', act: () => move(1, 'failed') },
  { keys: ['N'], name: 'N', what: 'Previous failure', act: () => move(-1, 'failed') },
  { keys: ['/'], name: '/', what: 'Filter', act: () => document.getElementById('filter')?.focus() },
  {
    keys: Object.keys(VIEW_KEYS),
    name: '1 2 3 4',
    what: 'Tests, Speedboard, Timeline, Imports',
    act: ({ key }) => {
      const chosen = VIEW_KEYS[key]!;
      if (chosen !== 'imports' || loads.value) view.value = chosen;
    },
  },
  { keys: ['?'], name: '?', what: 'This list', act: showHelp },
];

const isField = (element: HTMLElement) => /^(INPUT|TEXTAREA|SELECT)$/.test(element.tagName);

/** Have the keys of every page, and `own`, do what they say. */
export function listenToKeys(own: Key[]) {
  window.addEventListener('keydown', event => {
    const { target } = event;
    if (!(target instanceof HTMLElement)) return;
    const isTyping = isField(target);
    if (event.key === 'Escape' && isTyping) return target.blur();
    if (document.querySelector('dialog[open]') || event.metaKey || event.ctrlKey || event.altKey) return;
    const found = [...own, ...KEYS].find(({ keys, always }) => keys.includes(event.key) && (always || !isTyping));
    // Enter on a button presses it.
    if (!found || (event.key === 'Enter' && target.tagName === 'BUTTON')) return;
    event.preventDefault();
    found.act(event);
  });
}

type HelpProps = { own: Key[] };

export const Help = ({ own }: HelpProps) => (
  <dialog id={HELP} closedby="any" class="help" aria-label="Keys">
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
