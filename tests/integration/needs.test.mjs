// What a test, a block and a file say that they need of the browser, and what the runner makes of
// it. Nothing here starts a browser, since a need is known to be lacking before one is there.

import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { test } from '@ferridriver/test';
import { run, workspace } from './support.mjs';

const CONFIG = `[test]
testMatch = ["*.test.ts", "*.feature"]
workers = 1

[[test.projects]]
name = "chromium"
[test.projects.use]
browserName = "chromium"

[[test.projects]]
name = "webkit"
[test.projects.use]
browserName = "webkit"
`;

/** Run `files`; answers what the JSON report says of each test, by project and title. */
async function ran(files) {
  const cwd = await workspace({ 'ferridriver.toml': CONFIG, ...files });
  const result = await run(['test', '--no-inherit', '--reporter', 'json=out.json'], { cwd });
  const report = JSON.parse(await readFile(join(cwd, 'out.json'), 'utf8').catch(() => '{"suites":[]}'));
  const tests = {};
  const visit = suite => {
    for (const spec of suite.specs ?? [])
      for (const entry of spec.tests) {
        const told = type => entry.annotations.filter(a => a.type === type).map(a => a.description);
        tests[`${entry.projectName} ${spec.title}`] = {
          status: entry.results[0]?.status ?? 'skipped',
          needs: told('needs'),
          why: told('skip'),
          tags: spec.tags,
        };
      }
    (suite.suites ?? []).forEach(visit);
  };
  report.suites.forEach(visit);
  return { result, tests };
}

test('the needs of the file, the blocks and the test add up', async () => {
  const { result, tests } = await ran({
    'a.test.ts': `import { test } from '@ferridriver/test';
test.describe.configure({ needs: 'route' });
test.beforeEach(() => console.log('a hook ran'));
test('plain', async () => {});
test.describe('outer', { needs: ['coverage'], tag: '@outer' }, () => {
  test.describe('inner', () => {
    test.describe.configure({ needs: 'metrics' });
    test('inside', { needs: 'pdf', tag: '@own', annotation: { type: 'issue', description: 'ACME-1' } }, async () => {});
  });
});
`,
  });
  assert.equal(result.code, 0, result.text);
  assert.deepEqual(tests['chromium plain'], { status: 'passed', needs: ['route'], why: [], tags: [] });
  assert.equal(tests['webkit plain'].status, 'passed');
  const inside = tests['webkit inside'];
  assert.equal(tests['chromium inside'].status, 'passed');
  assert.equal(inside.status, 'skipped');
  assert.deepEqual([...inside.needs].sort(), ['coverage', 'metrics', 'pdf', 'route']);
  assert.deepEqual(inside.tags.map(tag => tag.replace(/^@/, '')).sort(), ['outer', 'own']);
  assert.equal(inside.why.length, 3, JSON.stringify(inside.why));
  assert.ok(inside.why.every(why => /^WebKit has no (coverage|metrics|pdf): .+\. Instead: use Chromium$/.test(why)), JSON.stringify(inside.why));
  assert.equal(result.text.match(/a hook ran/g).length, 3);
});

test('a scenario says it in a tag', async () => {
  const { result, tests } = await ran({
    'a.feature': `@needs:route
Feature: Printing
  @needs:pdf
  Scenario: prints
`,
  });
  assert.equal(result.code, 0, result.text);
  assert.equal(tests['chromium prints'].status, 'passed');
  assert.equal(tests['webkit prints'].status, 'skipped');
  assert.deepEqual([...tests['webkit prints'].needs].sort(), ['pdf', 'route']);
  assert.match(tests['webkit prints'].why.join(), /^WebKit has no pdf: /);
});

for (const [where, body] of [
  ['a test', `test('a', { needs: ['pfd'] }, async () => {});`],
  ['a block', `test.describe('a', { needs: 'pfd' }, () => {});`],
  ['a file', `test.describe.configure({ needs: 'pfd' });`],
]) {
  test(`a name that is no feature fails the file at the line of ${where}`, async () => {
    const { result } = await ran({ 'a.test.ts': `import { test } from '@ferridriver/test';\n\n${body}\ntest('b', async () => {});\n` });
    assert.notEqual(result.code, 0, result.text);
    assert.match(result.text, /unknown feature "pfd"; did you mean "pdf"\?/);
    assert.match(result.text, /a\.test\.ts:3/);
  });
}
