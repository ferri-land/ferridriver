import assert from 'node:assert/strict';
import { test } from '@ferridriver/test';
import { run, workspace } from './support.mjs';

// Each spec waits for the other to have started, so that they are in two
// workers. Both share one browser and register the same name.
const spec = (mine, other, tag) => `import { existsSync, writeFileSync } from 'node:fs';
  import { test, expect, selectors } from '@ferridriver/test';
  import { join } from 'node:path';
  const started = name => join(import.meta.dirname, name + '.started');
  test('${mine}', async ({ page }) => {
    await selectors.register('mine', () => ({ queryAll: root => Array.from(root.querySelectorAll('${tag}')) }));
    selectors.setTestIdAttribute('data-${mine}');
    writeFileSync(started('${mine}'), '');
    await expect.poll(() => existsSync(started('${other}'))).toBe(true);
    await page.setContent('<h1 data-one=x data-two=y>h1</h1><h2 data-one=y data-two=x>h2</h2>');
    expect(await page.locator('mine=').textContent()).toBe('${tag}');
    expect(await page.locator('body', { has: page.locator('mine=') }).count()).toBe(1);
    expect(await page.getByTestId('x').textContent()).toBe('${tag}');
    await page.setContent('<${tag}><input></${tag}>');
    await page.locator('mine= >> input').fill('text');
    expect(await page.locator('mine= >> input').inputValue()).toBe('text');
  });`;

for (const browser of ['chromium', 'firefox', 'webkit']) {
  test(`a worker of ${browser} has selector engines and a test id attribute of its own`, async () => {
    const cwd = await workspace({ 'one.spec.ts': spec('one', 'two', 'h1'), 'two.spec.ts': spec('two', 'one', 'h2') });
    const result = await run(['test', '--no-inherit', '--headless', '--browser', browser, '--workers', '2'], { cwd });
    assert.equal(result.code, 0, result.text);
    assert.match(result.text, /2 passed/, result.text);
  });
}
