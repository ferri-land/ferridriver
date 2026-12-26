// What is on show of the tests that a page holds, and how. Tests change far more often than the
// screen is drawn, so they are plain objects: whoever changes them raises the signals of what is
// on show.

import { batch, computed, effect, signal } from '@preact/signals';
import { type Counts, type Loads, type Test, type Verdict, countVerdicts } from '../model';
import { type Group, type Grouping, type Sort, Tree } from '../tree';

/** The tests to look through. */
export type Source = { tests: Map<string, Test>; projects: () => string[]; root: () => string };

let held: Source = { tests: new Map(), projects: () => [], root: () => '' };

/** Have `setting` outlive the page, where storage is to be had. */
export function keep<S extends { value: unknown }>(name: string, setting: S): S {
  const key = `ferridriver.${name}`;
  try {
    const known = localStorage.getItem(key);
    if (known !== null) setting.value = JSON.parse(known);
  } catch {}
  let isFirst = true;
  effect(() => {
    const written = JSON.stringify(setting.value);
    if (!isFirst) {
      try {
        localStorage.setItem(key, written);
      } catch {}
    }
    isFirst = false;
  });
  return setting;
}

export type View = 'tests' | 'speedboard' | 'timeline' | 'imports';
export type Theme = 'system' | 'light' | 'dark';

export const view = signal<View>('tests');
export const theme = keep('theme', signal<Theme>('system'));
export const sidebarWidth = keep('sidebar', signal(340));

/** How long the test files took to load, where that is known. */
export const loads = signal<Loads | undefined>(undefined);

export const grouping = signal<Grouping>('file');
export const filterText = signal('');
export const verdicts = signal<ReadonlySet<Verdict>>(new Set());
export const projects = signal<string[]>([]);
export const sort = signal<Sort>('order');
export const collapsed = signal<ReadonlySet<string>>(new Set());

/** Raised when tests come or go, or the filter has to look again. */
export const listed = signal(0);
/** Raised when what is on show may have changed. */
export const ticked = signal(0);
export const selectedId = signal<string | undefined>(undefined);
export const selectedTicked = signal(0);

export const projectNames = computed(() => {
  listed.value;
  return held.projects();
});

export const tree = computed(() => {
  listed.value;
  const shown = new Set(projects.value.filter(name => projectNames.value.includes(name)));
  const filter = { text: filterText.value, verdicts: verdicts.value, projects: shown };
  return new Tree(held.tests.values(), filter, sort.value, held.root(), grouping.value);
});

export const rows = computed(() => tree.value.rows(collapsed.value));

export const counts = signal<Counts>(countVerdicts([]));
export const tags = computed(() => {
  listed.value;
  const known = new Set<string>();
  for (const test of held.tests.values()) for (const tag of test.tags) known.add(tag);
  return [...known].sort();
});

export const selected = computed(() => {
  selectedTicked.value;
  listed.value;
  return selectedId.value ? held.tests.get(selectedId.value) : undefined;
});

/** Look through `source` from now on. */
export function browse(source: Source) {
  held = source;
  relisted();
}

/** Tests have come or gone. */
export const relisted = () => {
  batch(() => {
    listed.value++;
    counts.value = countVerdicts(held.tests.values());
  });
};

/** Show what became of the tests that have `changed`. */
export function redraw(changed: Set<Test>) {
  batch(() => {
    for (const test of changed) tree.peek().update(test);
    counts.value = countVerdicts(held.tests.values());
    ticked.value++;
    if ([...changed].some(test => test.id === selectedId.peek())) selectedTicked.value++;
  });
}

export function select(test: Test | undefined) {
  selectedId.value = test?.id;
  if (test) view.value = 'tests';
}

export const toggled = <T,>(set: ReadonlySet<T>, items: Iterable<T>, on: boolean) => {
  const next = new Set(set);
  for (const item of items) on ? next.add(item) : next.delete(item);
  return next;
};

export const toggleGroup = (group: Group) => {
  collapsed.value = toggled(collapsed.value, [group.key], !collapsed.value.has(group.key));
};

export const toggleVerdict = (verdict: Verdict) => {
  verdicts.value = toggled(verdicts.value, [verdict], !verdicts.value.has(verdict));
};

export function setAllCollapsed(on: boolean) {
  const keys: string[] = [];
  const visit = (group: Group) => {
    keys.push(group.key);
    group.groups.forEach(visit);
  };
  tree.peek().files.forEach(visit);
  collapsed.value = new Set(on ? keys : []);
}

/** Go to the next test on show, or the next that failed. */
export function move(by: 1 | -1, only?: Verdict) {
  const tests = rows.peek().flatMap(row => (row.kind === 'test' ? [row.test] : []));
  const from = tests.findIndex(test => test.id === selectedId.peek());
  for (let at = from + by; at >= 0 && at < tests.length; at += by) {
    if (!only || tests[at]!.verdict === only) return select(tests[at]);
  }
}
