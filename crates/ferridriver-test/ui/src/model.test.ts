import { expect, test } from 'bun:test';
import type { Test, Verdict } from './model';
import { TestModel } from './tele';
import { type Filter, Tree, verdictOfGroup } from './tree';

const FILTER: Filter = { text: '', verdicts: new Set(), projects: new Set() };

const listed = (...entries: any[]) => [
  { method: 'onConfigure', params: { config: { rootDir: '/w', workers: 2, version: '1', projects: [{ name: 'p', outputDir: 'out' }] } } },
  { method: 'onProject', params: { project: { name: 'p', suites: [{ title: 'a.spec.ts', entries }] } } },
];

const entry = (testId: string, title = testId, tags: string[] = []) => ({ testId, title, tags, location: { file: 'a.spec.ts', line: 3 } });

const model = (...entries: any[]) => {
  const model = new TestModel(({ path }) => path);
  model.list(listed(...entries));
  return model;
};

const begin = (testId: string, run = 1, repeat = 0, retry = 0) => ({
  method: 'onTestBegin',
  params: { testId, result: { id: `${testId}-${repeat}-${retry}`, retry, startTime: 0, parallelIndex: 0, ferridriver: { run, repeat } } },
});

const end = (testId: string, status: string, repeat = 0, retry = 0, expectedStatus = 'passed') => ({
  method: 'onTestEnd',
  params: { test: { testId, expectedStatus }, result: { id: `${testId}-${repeat}-${retry}`, status, duration: 5 } },
});

const verdictAfter = (...events: any[]) => {
  const it = model(entry('t'));
  for (const event of events) it.receive(event);
  return it.tests.get('t')!.verdict;
};

test('a verdict weighs attempts, repetitions and what was expected', () => {
  const cases: [Verdict, ...any[]][] = [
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
  for (const event of [begin('t'), end('t', 'failed'), begin('t', 2, 1), begin('t', 2, 0), end('t', 'passed', 0), end('t', 'passed', 1)])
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
  it.receive({ method: 'onStepBegin', params: { ...at, step: { id: '1', title: 'outer', category: 'test.step', startTime: 0 } } });
  it.receive({ method: 'onStepBegin', params: { ...at, step: { id: '2', parentStepId: '1', title: 'inner', category: 'pw:api', startTime: 0 } } });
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
  expect([file!.title, file!.counts.total, verdictOfGroup(file!)]).toEqual(['a.spec.ts', 3, 'none']);
  for (const event of [begin('a'), end('a', 'passed'), begin('b'), end('b', 'failed'), begin('c'), end('c', 'passed')]) {
    it.receive(event);
    for (const test of it.takeChanged()) tree.update(test);
  }
  expect([file!.counts.passed, file!.counts.failed, file!.counts.none]).toEqual([2, 1, 0]);
  expect(file!.groups[0]!.counts).toMatchObject({ total: 2, passed: 1, failed: 1 });
  expect(verdictOfGroup(file!)).toBe('failed');
});

test('rows are those of open groups that pass the filter', () => {
  const it = model({ title: 'cart', entries: [entry('adds', 'adds', ['@smoke']), entry('pays')] }, entry('search'));
  const rows = (filter: Partial<Filter>, collapsed: string[] = []) =>
    new Tree(it.tests.values(), { ...FILTER, ...filter }, 'order', '/w').rows(new Set(collapsed)).map(row => (row.kind === 'test' ? row.test.title : row.title));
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
    entries: Array.from({ length: 40 }, (_, at) => ({ ...entry(`${file}-${at}`), location: { file: `f${file}`, line: at } })),
  }));
  const started = performance.now();
  it.list([listed()[0]!, { method: 'onProject', params: { project: { name: 'p', suites } } }]);
  const tree = new Tree(it.tests.values(), FILTER, 'order', '/w');
  for (const id of it.tests.keys()) {
    it.receive(begin(id));
    it.receive(end(id, 'passed'));
  }
  for (const test of it.takeChanged()) tree.update(test as Test);
  expect(tree.files.every(file => file.counts.passed === 40)).toBe(true);
  expect(performance.now() - started).toBeLessThan(1000);
});
