// The tests as a tree of files and blocks, flattened into the rows that are on show.

import { type Counts, countVerdicts, durationOf, type Test, type Verdict } from './model';

export type Group = {
  kind: 'file' | 'block';
  key: string;
  title: string;
  file: string;
  line: number;
  depth: number;
  parent: Group | undefined;
  groups: Group[];
  tests: Test[];
  counts: Counts;
};

/** A test with what it is in each project. */
export type Case = { kind: 'test'; key: string; depth: number; parent: Group; tests: Test[] };

export type Row = Group | Case;

export type Sort = 'order' | 'slowest' | 'failed' | 'name';

/** What the outermost groups are: files, or the outermost blocks of all files. */
export type Grouping = 'file' | 'block';

export type Filter = {
  text: string;
  verdicts: ReadonlySet<Verdict>;
  projects: ReadonlySet<string>;
};

/** Words, each of which has to be there; `-word` must not be, and `@tag` matches a whole tag. */
export function matcherOf({ text, verdicts, projects }: Filter): (test: Test) => boolean {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  const has = (test: Test, word: string) =>
    word.startsWith('@') ? test.tags.some(tag => tag.toLowerCase() === word) : test.haystack.includes(word);
  return test =>
    (!projects.size || projects.has(test.project)) &&
    (!verdicts.size || verdicts.has(test.verdict)) &&
    words.every(word => (word.length > 1 && word.startsWith('-') ? !has(test, word.slice(1)) : has(test, word)));
}

const RANK: Record<Verdict, number> = { failed: 0, flaky: 1, running: 2, queued: 3, none: 4, passed: 5, skipped: 6 };

/** What several tests come to together, for one icon. */
export function verdictOfAll(counts: Counts): Verdict {
  if (counts.running) return 'running';
  if (counts.failed) return 'failed';
  if (counts.queued) return 'queued';
  if (counts.flaky) return 'flaky';
  if (counts.none) return 'none';
  return counts.passed ? 'passed' : 'skipped';
}

export class Tree {
  files: Group[] = [];
  /** Which verdict each test is counted under in its groups, and where. */
  private counted = new Map<Test, { verdict: Verdict; parent: Group }>();

  constructor(tests: Iterable<Test>, filter: Filter, sort: Sort, root: string, grouping: Grouping = 'file') {
    const matches = matcherOf(filter);
    const groups = new Map<string, Group>();
    for (const test of tests) {
      if (!matches(test)) continue;
      const byFile = grouping === 'file';
      const outermost = byFile ? titleOf(test.file, root) : (test.path[0] ?? '<anonymous>');
      let parent = this.group(groups, undefined, byFile ? test.file : outermost, outermost, test, grouping);
      for (const title of byFile ? test.path : test.path.slice(1))
        parent = this.group(groups, parent, `${parent.key}\u0000${title}`, title, test, 'block');
      parent.tests.push(test);
      this.counted.set(test, { verdict: test.verdict, parent });
    }
    for (const file of this.files) this.settle(file, sort);
    this.sortGroups(this.files, sort);
  }

  private group(
    groups: Map<string, Group>,
    parent: Group | undefined,
    key: string,
    title: string,
    test: Test,
    kind: Group['kind'],
  ): Group {
    const known = groups.get(key);
    if (known) return known;
    const depth = parent ? parent.depth + 1 : 0;
    const line = kind === 'file' ? 1 : test.line;
    const added: Group = {
      kind,
      key,
      title,
      file: test.file,
      line,
      depth,
      parent,
      groups: [],
      tests: [],
      counts: countVerdicts([]),
    };
    groups.set(key, added);
    (parent?.groups ?? this.files).push(added);
    return added;
  }

  private settle(group: Group, sort: Sort) {
    group.counts = countVerdicts(group.tests);
    for (const inner of group.groups) {
      this.settle(inner, sort);
      for (const [verdict, count] of Object.entries(inner.counts)) group.counts[verdict as Verdict] += count;
    }
    if (sort === 'slowest') group.tests.sort((a, b) => durationOf(b) - durationOf(a));
    if (sort === 'failed') group.tests.sort((a, b) => RANK[a.verdict] - RANK[b.verdict]);
    if (sort === 'name') group.tests.sort((a, b) => a.title.localeCompare(b.title));
    this.sortGroups(group.groups, sort);
  }

  private sortGroups(groups: Group[], sort: Sort) {
    const slowest = (group: Group): number =>
      Math.max(-1, ...group.tests.slice(0, 1).map(durationOf), ...group.groups.map(slowest));
    if (sort === 'slowest') groups.sort((a, b) => slowest(b) - slowest(a));
    if (sort === 'failed') groups.sort((a, b) => b.counts.failed - a.counts.failed || b.counts.flaky - a.counts.flaky);
    if (sort === 'name') groups.sort((a, b) => a.title.localeCompare(b.title));
  }

  /** Count `test` under what it has come to, in every group that it is in. */
  update(test: Test) {
    const counted = this.counted.get(test);
    if (!counted || counted.verdict === test.verdict) return;
    for (let group: Group | undefined = counted.parent; group; group = group.parent) {
      group.counts[counted.verdict]--;
      group.counts[test.verdict]++;
    }
    counted.verdict = test.verdict;
  }

  has(test: Test) {
    return this.counted.has(test);
  }

  /** Every test that is not filtered out, in the order on show. */
  *tests(groups = this.files): Generator<Test> {
    for (const group of groups) {
      yield* this.tests(group.groups);
      yield* group.tests;
    }
  }

  rows(collapsed: ReadonlySet<string>): Row[] {
    const rows: Row[] = [];
    const add = (group: Group) => {
      rows.push(group);
      if (collapsed.has(group.key)) return;
      group.groups.forEach(add);
      for (const tests of casesOf(group.tests))
        rows.push({ kind: 'test', key: tests[0]!.id, depth: group.depth + 1, parent: group, tests });
    };
    this.files.forEach(add);
    return rows;
  }
}

/** The tests of one block, those together that are one test in several projects. */
export function casesOf(tests: Test[]): Test[][] {
  const cases = new Map<string, Test[]>();
  for (const test of tests) {
    // A name that a project has twice is of two tests.
    let at = 0;
    while (cases.get(`${at} ${test.title}`)?.some(other => other.project === test.project)) at++;
    const key = `${at} ${test.title}`;
    cases.set(key, [...(cases.get(key) ?? []), test]);
  }
  return [...cases.values()];
}

export const isSameTest = (a: Test, b: Test) =>
  a.title === b.title && a.file === b.file && a.path.join('\0') === b.path.join('\0');

export function titleOf(file: string, root: string) {
  const inside = file.startsWith(root) ? file.slice(root.length).replace(/^[/\\]/, '') : file;
  return inside || file;
}

export function* testsOf(group: Group): Generator<Test> {
  for (const inner of group.groups) yield* testsOf(inner);
  yield* group.tests;
}
