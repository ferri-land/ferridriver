// What is on show of the tests that a page holds, and how. Tests change far more often than the
// screen is drawn, so they are plain objects: whoever changes them raises the signals of what is
// on show.

import { batch, computed, signal } from '@preact/signals';

import { follow } from '../follow';
import { type Counts, countVerdicts, type Loads, type Test, type Verdict } from '../model';
import { keep } from '../storage';
import { type Group, type Grouping, isSameTest, matcherOf, type Sort, Tree } from '../tree';

/** The tests to look through. */
export type Source = { tests: Map<string, Test>; projects: () => string[]; root: () => string };

let held: Source = { tests: new Map(), projects: () => [], root: () => '' };

export type View = 'tests' | 'speedboard' | 'timeline' | 'imports';
export type Theme = 'system' | 'light' | 'dark';

export const view = signal<View>('tests');
export const theme = keep('theme', signal<Theme>('system'));
export const sidebarWidth = keep('sidebar', signal(380));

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
  follow(listed);
  return held.projects();
});

export const tree = computed(() => {
  follow(listed);
  const filter = { text: filterText.value, verdicts: verdicts.value, projects: new Set(chosenProjects.value) };
  return new Tree(held.tests.values(), filter, sort.value, held.root(), grouping.value);
});

export const rows = computed(() => tree.value.rows(collapsed.value));

export const counts = signal<Counts>(countVerdicts([]));
/** What the tests came to that the filter lets through, were it not for the results it asks for. */
export const filteredCounts = computed(() => {
  follow(ticked, listed);
  const filter = { text: filterText.value, verdicts: new Set<Verdict>(), projects: new Set(chosenProjects.value) };
  if (!filter.text && !filter.projects.size) return counts.value;
  return countVerdicts([...held.tests.values()].filter(matcherOf(filter)));
});

export const tags = computed(() => {
  follow(listed);
  const known = new Set<string>();
  for (const test of held.tests.values()) for (const tag of test.tags) known.add(tag);
  return [...known].sort();
});

/** The words of the filter, of which a tag is one. */
const words = () => filterText.value.split(/\s+/).filter(Boolean);

export const chosenTags = computed(() => tags.value.filter(tag => words().includes(tag)));

export function toggleTag(tag: string) {
  const rest = words().filter(word => word !== tag);
  filterText.value = (words().includes(tag) ? rest : [...rest, tag]).join(' ');
}

/** Those that were chosen in another run and are not in this one do not count. */
export const chosenProjects = computed(() => projects.value.filter(name => projectNames.value.includes(name)));

export function toggleProject(name: string) {
  const chosen = projects.value;
  projects.value = chosen.includes(name) ? chosen.filter(other => other !== name) : [...chosen, name];
}

/** Whether the filter leaves any tests out. */
export const isFiltered = computed(() => !!filterText.value || !!verdicts.value.size || !!chosenProjects.value.length);

export const selected = computed(() => {
  follow(selectedTicked);
  follow(listed);
  return selectedId.value ? held.tests.get(selectedId.value) : undefined;
});

/** The chosen test in each project that has it. */
export const variants = computed(() => {
  const test = selected.value;
  if (!test || projectNames.value.length < 2) return [];
  return [...held.tests.values()].filter(other => isSameTest(other, test));
});

/** Of one test in several projects, that which failed, or that of the project that was looked at. */
export function select(tests: Test[]) {
  const project = selected.peek()?.project;
  selectOne(tests.find(test => test.verdict === 'failed') ?? tests.find(test => test.project === project) ?? tests[0]);
}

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

export function selectOne(test: Test | undefined) {
  selectedId.value = test?.id;
  if (test) view.value = 'tests';
}

export const toggled = <T>(set: ReadonlySet<T>, items: Iterable<T>, on: boolean) => {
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
  const cases = rows.peek().flatMap(row => (row.kind === 'test' ? [row.tests] : []));
  const from = cases.findIndex(tests => tests.some(test => test.id === selectedId.peek()));
  for (let at = from + by; at >= 0 && at < cases.length; at += by) {
    if (!only || cases[at]!.some(test => test.verdict === only)) return select(cases[at]!);
  }
}
