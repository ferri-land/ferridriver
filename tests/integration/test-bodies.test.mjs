import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { test } from '@ferridriver/test';
import { run, workspace } from './support.mjs';

const CONFIG = `[test]
testMatch = ["*.test.ts"]
workers = 1
`;

/** Run `body` as a test file; answers the JSON report's entry of each test by its title. */
async function ran(body, config = '') {
  const cwd = await workspace({ 'ferridriver.toml': CONFIG + config, 'a.test.ts': body });
  const result = await run(['test', '--no-inherit', '--reporter', 'json=out.json'], { cwd });
  const report = JSON.parse(await readFile(join(cwd, 'out.json'), 'utf8').catch(() => '{"suites":[]}'));
  const tests = new Map();
  const visit = suite => {
    for (const spec of suite.specs ?? []) tests.set(spec.title, spec.tests[0]);
    for (const inner of suite.suites ?? []) visit(inner);
  };
  report.suites.forEach(visit);
  const only = title => {
    const found = tests.get(title);
    assert.ok(found, `no test titled ${title}\n${result.text}`);
    return { ...found, ...found.results[0], status: found.results[0].status };
  };
  const message = title => (only(title).errors ?? []).map(error => error.message).join('\n');
  return { result, only, message };
}

const LOG = `import { test, expect } from '@ferridriver/test';
const log: string[] = [];
`;

test('a body is handed its fixtures and testInfo', async () => {
  const { result } = await ran(`${LOG}
test('scalars', async ({ browserName, headless, isMobile, hasTouch }, info) => {
  expect([browserName, headless, isMobile, hasTouch]).toEqual(['chromium', true, false, false]);
  expect([info.title, info.workerIndex, info.project.name, info.expectedStatus]).toEqual(['scalars', 0, '', 'passed']);
});
test.each([{ name: 'Alice', n: 1 }, { name: 'Bob', n: 2 }])('row $name', async ({ browserName }, row) => {
  expect(row.n).toBe(row.name === 'Bob' ? 2 : 1);
});
test('attaches', async ({}, info) => {
  await info.attach('positional', 'text/plain', Buffer.from('hello'));
  await info.attach('bag', { body: 'world', contentType: 'text/x-custom' });
  expect(info.attachments.map(a => [a.name, a.contentType, a.body.toString()]))
    .toEqual([['positional', 'text/plain', 'hello'], ['bag', 'text/x-custom', 'world']]);
  info.annotations.push({ type: 'issue', description: 'ACME-9' });
  expect(info.annotations).toHaveLength(1);
  expect(info.outputPath('a', 'b.txt').replaceAll('\\\\', '/')).toMatch(/\\/a\\/b\\.txt$/);
  expect(info.snapshotPath('x.png')).toMatch(/x.*\\.png$/);
});`, '[test.browser]\nheadless = true\n');
  assert.equal(result.code, 0, result.text);
});

test('modifiers called in a body', async () => {
  const { only, message } = await ran(`${LOG}
test('skips', async () => { test.skip(true, 'not here'); throw new Error('unreachable'); });
test('fails expectedly', async () => { test.fail(); throw new Error('intended'); });
test('slow', async ({}, info) => {
  test.slow();
  expect(info.timeout).toBe(90000);
  test.setTimeout(1234);
  expect(info.timeout).toBe(1234);
});
test('a false condition', async ({ browserName }) => { test.skip(browserName === 'firefox', 'firefox only'); });
test('a callback', async () => { test.skip(() => true, 'nope'); });`);
  assert.equal(only('skips').status, 'skipped');
  assert.ok(only('skips').annotations.some(a => a.type === 'skip' && a.description === 'not here'));
  assert.equal(only('fails expectedly').expectedStatus, 'failed');
  assert.equal(only('fails expectedly').status, 'failed');
  assert.equal(only('slow').status, 'passed', message('slow'));
  assert.equal(only('a false condition').status, 'passed');
  assert.match(message('a callback'), /test\.skip\(\) with a function can only be called inside describe block/);
});

test('modifiers of a describe block', async () => {
  const { only, message } = await ran(`${LOG}
test.describe('skipped', () => {
  test.skip(({ browserName }) => browserName === 'chromium', 'chromium only');
  test('is skipped', async () => { throw new Error('unreachable'); });
});
test.describe('left alone', () => {
  test.skip(({ browserName }) => browserName === 'firefox', 'firefox only');
  test.skip(false, 'never');
  test('runs', async () => {});
});
test.describe('failing', () => { test.fail(() => true, 'known bad'); test('expected to fail', async () => {}); });
test.describe('slow', () => {
  test.slow(() => true);
  test('is slow', async ({}, info) => { expect(info.timeout).toBe(90000); });
});
test.describe('annotated', () => { test.skip(true, 'not yet'); test('never runs', async () => {}); });`);
  assert.equal(only('is skipped').status, 'skipped');
  assert.equal(only('runs').status, 'passed');
  assert.deepEqual(only('runs').annotations, []);
  assert.equal(only('expected to fail').expectedStatus, 'failed');
  assert.equal(only('expected to fail').status, 'passed');
  assert.equal(only('is slow').status, 'passed', message('is slow'));
  assert.ok(only('never runs').annotations.some(a => a.type === 'skip' && a.description === 'not yet'));
});

test('steps nest, answer what their body does, and pass its failure on', async () => {
  const { only, message } = await ran(`${LOG}
test('steps', async () => {
  const answer = await test.step('outer', async () => {
    await test.step('inner', async () => {});
    return 42;
  });
  expect(answer).toBe(42);
});
test('failing step', async () => { await test.step('boom', async () => { throw new Error('step exploded'); }); });`);
  const [outer] = only('steps').steps.filter(step => step.title === 'outer');
  assert.deepEqual(outer.steps.map(step => step.title), ['inner']);
  assert.match(message('failing step'), /step exploded/);
  const [boom] = only('failing step').steps.filter(step => step.title === 'boom');
  assert.match(JSON.stringify(boom.error), /step exploded/);
});

test('fixtures are set up once, torn down after the test, and take the config for an option', async () => {
  const { result, message } = await ran(`${LOG}
const extended = test.extend({
  greeting: async ({ browserName }, use) => {
    log.push('greeting up');
    await use('hello from ' + browserName);
    log.push('greeting down');
  },
  server: [async ({}, use) => { log.push('server up'); await use('srv-' + log.filter(line => line === 'server up').length); }, { scope: 'worker' }],
  port: [4321, { option: true }],
  zone: ['here', { option: true }],
});
extended('first', async ({ greeting, port, server }) => { log.push([greeting, port, server].join()); });
extended.describe('elsewhere', () => {
  extended.use({ zone: 'there' });
  extended('second', async ({ port, server, zone }) => { log.push([port, server, zone].join()); });
});
test('log', () => {
  expect(log.filter(line => line !== 'server up'))
    .toEqual(['greeting up', 'hello from chromium,9999,srv-1', 'greeting down', '9999,srv-1,there']);
  expect(log.filter(line => line === 'server up')).toHaveLength(1);
});`, '[test.use]\nport = 9999\n');
  assert.equal(result.code, 0, message('log') || result.text);
});

test('beforeEach and afterEach run around a body that fails too', async () => {
  const { only, message } = await ran(`import { test } from '@ferridriver/test';
import { appendFileSync, readFileSync } from 'node:fs';
const note = (line: string) => appendFileSync('log.txt', line + '\\n');
test.beforeEach(({ browserName }) => note('before ' + browserName));
test.afterEach(() => note('after'));
test('body', () => note('body'));
test('failing body', () => { note('failing body'); throw new Error('body failed'); });
test('log', () => { throw new Error(readFileSync('log.txt', 'utf8').trim().split('\\n').join()); });`);
  assert.equal(only('body').status, 'passed');
  assert.match(message('failing body'), /body failed/);
  assert.match(message('log'), /before chromium,body,after,before chromium,failing body,after,before chromium/);
});

test('a fixture that never calls use() fails its test', async () => {
  const { message } = await ran(`${LOG}
const extended = test.extend({ broken: async ({}, use) => 'never used' });
extended('needs broken', async ({ broken }) => {});`);
  assert.match(message('needs broken'), /finished without calling use\(\)/);
});

const UNKNOWN = {
  'Test has unknown parameter "deployment".': `test('asks', async ({ deployment }) => {});`,
  'beforeEach hook has unknown parameter "notAFixture".':
    `test.beforeEach(async ({ notAFixture }) => {}); test('asks', async () => {});`,
};
for (const [message, body] of Object.entries(UNKNOWN)) {
  test(`it is an error that a ${message.replace('.', '')}`, async () => {
    const { result } = await ran(LOG + body);
    assert.notEqual(result.code, 0, result.text);
    assert.ok(result.text.includes(message), result.text);
  });
}
