import { expect, test } from 'bun:test';

import { lanesOf, type Status, type Test, type Verdict } from './model';
import { plain, ticksOf } from './shared/format';
import { TestModel } from './tele';
import { type Filter, Tree, verdictOfAll } from './tree';
import type { TeleEvent, WireSuite } from './wire';

const FILTER: Filter = { text: '', verdicts: new Set(), projects: new Set() };

const listed = (...entries: WireSuite['entries']): TeleEvent[] => [
  {
    method: 'onConfigure',
    params: { config: { rootDir: '/w', workers: 2, version: '1', projects: [{ name: 'p', outputDir: 'out' }] } },
  },
  { method: 'onProject', params: { project: { name: 'p', suites: [{ title: 'a.spec.ts', entries }] } } },
];

const entry = (testId: string, title = testId, tags: string[] = []) => ({
  testId,
  title,
  tags,
  location: { file: 'a.spec.ts', line: 3 },
});

const model = (...entries: WireSuite['entries']) => {
  const model = new TestModel(({ path }) => path);
  model.list(listed(...entries));
  return model;
};

const begin = (testId: string, run = 1, repeat = 0, retry = 0): TeleEvent => ({
  method: 'onTestBegin',
  params: {
    testId,
    result: { id: `${testId}-${repeat}-${retry}`, retry, startTime: 0, parallelIndex: 0, ferridriver: { run, repeat } },
  },
});

const end = (testId: string, status: Status, repeat = 0, retry = 0, expectedStatus: Status = 'passed'): TeleEvent => ({
  method: 'onTestEnd',
  params: { test: { testId, expectedStatus }, result: { id: `${testId}-${repeat}-${retry}`, status, duration: 5 } },
});

const verdictAfter = (...events: TeleEvent[]) => {
  const it = model(entry('t'));
  for (const event of events) it.receive(event);
  return it.tests.get('t')!.verdict;
};

test('a verdict weighs attempts, repetitions and what was expected', () => {
  const cases: [Verdict, ...TeleEvent[]][] = [
    ['none'],
    ['running', begin('t')],
    ['passed', begin('t'), end('t', 'passed')],
    ['failed', begin('t'), end('t', 'timedOut')],
    ['passed', begin('t'), end('t', 'failed', 0, 0, 'failed')],
    ['failed', begin('t'), end('t', 'passed', 0, 0, 'failed')],
    ['skipped', begin('t'), end('t', 'skipped', 0, 0, 'skipped')],
    ['flaky', begin('t'), end('t', 'failed'), begin('t', 1, 0, 1), end('t', 'passed', 0, 1)],
    // Of repetitions, one that fails is no flake: it was not tried again.
    ['failed', begin('t'), end('t', 'failed'), begin('t', 1, 1), end('t', 'passed', 1)],
  ];
  for (const [verdict, ...events] of cases) expect(verdictAfter(...events)).toBe(verdict);
});

test('another run replaces the results, also when its repetitions begin out of order', () => {
  const it = model(entry('t'));
  for (const event of [
    begin('t'),
    end('t', 'failed'),
    begin('t', 2, 1),
    begin('t', 2, 0),
    end('t', 'passed', 0),
    end('t', 'passed', 1),
  ])
    it.receive(event);
  expect(it.tests.get('t')!.results.map(result => result.repeat)).toEqual([1, 0]);
  expect(it.tests.get('t')!.verdict).toBe('passed');
});

test('a list keeps the results of what is still there, in the new order', () => {
  const it = model(entry('a'), entry('b'), entry('c'));
  it.receive(begin('b'));
  it.receive(end('b', 'passed'));
  const held = it.tests.get('b');
  it.list(listed(entry('c'), entry('b', 'renamed')));
  expect([...it.tests.keys()]).toEqual(['c', 'b']);
  expect(it.tests.get('b')).toBe(held);
  expect([held!.title, held!.verdict]).toEqual(['renamed', 'passed']);
});

test('steps nest, and output joins up', () => {
  const it = model(entry('t'));
  const at = { testId: 't', resultId: 't-0-0' };
  it.receive(begin('t'));
  it.receive({
    method: 'onStepBegin',
    params: { ...at, step: { id: '1', title: 'outer', category: 'test.step', startTime: 0 } },
  });
  it.receive({
    method: 'onStepBegin',
    params: { ...at, step: { id: '2', parentStepId: '1', title: 'inner', category: 'pw:api', startTime: 0 } },
  });
  it.receive({ method: 'onStepEnd', params: { ...at, step: { id: '2', duration: 4, error: { message: 'no' } } } });
  for (const data of ['a', 'b']) it.receive({ method: 'onStdIO', params: { ...at, type: 'stdout', data } });
  const [result] = it.tests.get('t')!.results;
  expect(result!.steps[0]!.steps[0]).toMatchObject({ title: 'inner', duration: 4, error: 'no' });
  expect(result!.output).toEqual([{ stream: 'stdout', text: 'ab' }]);
});

test('a run that was stopped leaves nothing waiting', () => {
  const it = model(entry('a'), entry('b'));
  it.queue(['a', 'b']);
  it.receive(begin('a'));
  it.endRun();
  expect([...it.tests.values()].map(test => test.verdict)).toEqual(['failed', 'none']);
});

test('groups count what their tests come to', () => {
  const it = model({ title: 'block', entries: [entry('a'), entry('b')] }, entry('c'));
  const tree = new Tree(it.tests.values(), FILTER, 'order', '/w');
  const [file] = tree.files;
  expect([file!.title, file!.counts.total, verdictOfAll(file!.counts)]).toEqual(['a.spec.ts', 3, 'none']);
  for (const event of [
    begin('a'),
    end('a', 'passed'),
    begin('b'),
    end('b', 'failed'),
    begin('c'),
    end('c', 'passed'),
  ]) {
    it.receive(event);
    for (const test of it.takeChanged()) tree.update(test);
  }
  expect([file!.counts.passed, file!.counts.failed, file!.counts.none]).toEqual([2, 1, 0]);
  expect(file!.groups[0]!.counts).toMatchObject({ total: 2, passed: 1, failed: 1 });
  expect(verdictOfAll(file!.counts)).toBe('failed');
});

test('rows are those of open groups that pass the filter', () => {
  const it = model({ title: 'cart', entries: [entry('adds', 'adds', ['@smoke']), entry('pays')] }, entry('search'));
  const rows = (filter: Partial<Filter>, collapsed: string[] = []) =>
    new Tree(it.tests.values(), { ...FILTER, ...filter }, 'order', '/w')
      .rows(new Set(collapsed))
      .map(row => (row.kind === 'test' ? row.tests[0]!.title : row.title));
  expect(rows({})).toEqual(['a.spec.ts', 'cart', 'adds', 'pays', 'search']);
  expect(rows({}, ['/w/a.spec.ts\u0000cart'])).toEqual(['a.spec.ts', 'cart', 'search']);
  expect(rows({ text: '@smoke' })).toEqual(['a.spec.ts', 'cart', 'adds']);
  expect(rows({ text: 'cart -adds' })).toEqual(['a.spec.ts', 'cart', 'pays']);
  expect(rows({ verdicts: new Set(['failed']) })).toEqual([]);
});

test('a large suite lists and updates quickly', () => {
  const it = new TestModel(() => undefined);
  const suites = Array.from({ length: 500 }, (_, file) => ({
    title: `f${file}`,
    entries: Array.from({ length: 40 }, (_, at) => ({
      ...entry(`${file}-${at}`),
      location: { file: `f${file}`, line: at },
    })),
  }));
  const started = performance.now();
  it.list([listed()[0]!, { method: 'onProject', params: { project: { name: 'p', suites } } }]);
  const tree = new Tree(it.tests.values(), FILTER, 'order', '/w');
  for (const id of it.tests.keys()) {
    it.receive(begin(id));
    it.receive(end(id, 'passed'));
  }
  for (const test of it.takeChanged()) tree.update(test);
  expect(tree.files.every(file => file.counts.passed === 40)).toBe(true);
  expect(performance.now() - started).toBeLessThan(1000);
});

test('a test is one row, whatever projects it is in', () => {
  const it = new TestModel(() => undefined);
  const suite = (project: string, ...names: string[]): TeleEvent => ({
    method: 'onProject',
    params: {
      project: {
        name: project,
        suites: [{ title: 'a.spec.ts', entries: names.map((name, at) => entry(`${project}-${name}-${at}`, name)) }],
      },
    },
  });
  it.list([listed()[0]!, suite('desktop', 'pays', 'twice', 'twice'), suite('mobile', 'pays', 'twice', 'twice')]);
  const rows = new Tree(it.tests.values(), FILTER, 'order', '/w').rows(new Set());
  const cases = rows.flatMap(row => (row.kind === 'test' ? [row.tests.map(test => test.id)] : []));
  expect(cases).toEqual([
    ['desktop-pays-0', 'mobile-pays-0'],
    ['desktop-twice-1', 'mobile-twice-1'],
    ['desktop-twice-2', 'mobile-twice-2'],
  ]);
});

test('a worker that takes the place of another has no lane of its own', () => {
  const ran = (worker: number, startTime: number, duration: number) => ({
    worker,
    startTime,
    duration,
    status: 'passed',
  });
  const tests = [ran(0, 0, 50), ran(1, 0, 100), ran(0, 50, 50), ran(2, 99, 40), ran(3, 60, 10), ran(4, 150, 10)].map(
    result => ({ results: [result] }) as unknown as Test,
  );
  expect(lanesOf(tests).map(lane => lane.map(({ result }) => result.worker))).toEqual([[0, 0, 2, 4], [1], [3]]);
});

test('ticks are round', () => {
  expect(ticksOf(1304)).toEqual([0, 500, 1000]);
  expect(ticksOf(1000)).toEqual([0, 200, 400, 600, 800, 1000]);
  expect(ticksOf(3)).toEqual([0, 1, 2, 3]);
});

test('the colours of a terminal are left out', () => {
  expect(plain('\u001b[31mred\u001b[39m and \u001b[1;4mbold')).toBe('red and bold');
});
