import assert from 'node:assert/strict';
import { test } from '@ferridriver/test';
import { passed, run, workspace } from './support.mjs';

const CONFIG = `[test]
testMatch = ["*.spec.ts"]
[test.browser]
headless = true
`;

/** How often the page a test asked for was there already, and how often not. */
async function pool(spec, config = CONFIG) {
  const cwd = await workspace({ 'ferridriver.toml': config, 'pool.spec.ts': spec });
  const result = await run(['test', '--no-inherit', '--headless', '--workers', '1', '--reporter', 'line'], {
    cwd,
    env: { FERRIDRIVER_DEBUG: 'ferridriver::worker' },
  });
  passed(result);
  const told = /context pool.*?hits=(\d+).*?misses=(\d+)|hits=(\d+) misses=(\d+)/.exec(result.text);
  assert.ok(told, result.text);
  return { hits: Number(told[1] ?? told[3]), misses: Number(told[2] ?? told[4]) };
}

const usual = (from, to) => `for (let i = ${from}; i < ${to}; i++) test('usual ' + i, async ({ page }) => {
  expect(await page.evaluate(() => navigator.language)).toBe('en-US');
});`;

test('a test with options of its own does not cost the others their prepared page', async () => {
  const { misses } = await pool(`import { test, expect } from '@ferridriver/test';
    test.describe('before', () => { ${usual(0, 3)} });
    test.describe('odd', () => {
      test.use({ locale: 'de-DE' });
      test('one', async ({ page }) => { expect(await page.evaluate(() => navigator.language)).toBe('de-DE'); });
    });
    test.describe('after', () => { ${usual(3, 10)} });`);
  // The odd one makes its own.
  assert.equal(misses, 1);
});

test('the pool follows when the options change for good', async () => {
  const { misses } = await pool(`import { test, expect } from '@ferridriver/test';
    ${usual(0, 3)}
    test.describe('from here on', () => {
      test.use({ locale: 'de-DE' });
      for (let i = 0; i < 8; i++) test('one ' + i, async ({ page }) => {
        expect(await page.evaluate(() => navigator.language)).toBe('de-DE');
      });
    });`);
  assert.equal(misses, 1);
});

test('contextPrewarm = 0 prepares nothing', async () => {
  const { hits } = await pool(`import { test, expect } from '@ferridriver/test'; ${usual(0, 4)}`,
    CONFIG.replace('[test.browser]', 'contextPrewarm = 0\n[test.browser]'));
  assert.equal(hits, 0);
});
