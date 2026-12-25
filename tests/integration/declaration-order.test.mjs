import assert from 'node:assert/strict';
import { test } from '@ferridriver/test';
import { passed, run, workspace } from './support.mjs';

// Each loop declares its tests on one line, so the line cannot tell their order.
const SPEC = `import { test } from '@ferridriver/test';
for (const user of ['x', 'y']) {
  test(user + ' signs in', () => {});
  test.describe(user, () => {
    test.beforeAll(() => console.log('ORDER ' + user + ' begins'));
    test.afterAll(() => console.log('ORDER ' + user + ' ends'));
    for (const what of ['orders', 'pays']) test(user + ' ' + what, () => console.log('ORDER ' + user + ' ' + what));
  });
}
test('leaves', () => {});
`;
const DECLARED = ['x signs in', 'x orders', 'x pays', 'y signs in', 'y orders', 'y pays', 'leaves'];

test('tests run and are listed in the order they were declared in', async () => {
  const cwd = await workspace({ 'ferridriver.toml': '[test]\ntestMatch = ["*.spec.ts"]\n', 'order.spec.ts': SPEC });
  const ran = await run(['test', '--no-inherit', '--workers', '1', '--reporter', 'line'], { cwd });
  passed(ran);
  const last = line => line.split(/ [›>] /).at(-1).trim();
  assert.deepEqual(ran.text.split('\n').filter(line => /^\[\d+\/7\]/.test(line)).map(last), DECLARED);
  assert.deepEqual([...ran.text.matchAll(/^ORDER (.*)$/gm)].map(found => found[1]), [
    'x begins', 'x orders', 'x pays', 'x ends', 'y begins', 'y orders', 'y pays', 'y ends']);

  const listed = await run(['test', '--no-inherit', '--list'], { cwd });
  passed(listed);
  assert.deepEqual(listed.text.split('\n').filter(line => line.includes(' > ')).map(last), DECLARED);
});
