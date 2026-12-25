import assert from 'node:assert/strict';
import { test } from '@ferridriver/test';
import { run, workspace } from './support.mjs';

for (const browser of ['chromium', 'firefox', 'webkit']) {
  for (const workers of ['1', '2']) {
    test(`a ${browser} that is lost fails its own test, not those after it, with ${workers} workers`, async () => {
      const next = [1, 2, 3, 4].map(n => `test('after ${n}', async ({ page }) => {
        await page.setContent('<p>here</p>');
        expect(await page.textContent('p')).toBe('here');
      });`).join('\n');
      const cwd = await workspace({ 'a.spec.ts': `import { test, expect } from '@ferridriver/test';
        test('loses it', async ({ page, browser }) => { await browser.close(); await page.title(); });
        ${next}` });
      const result = await run(['test', '--no-inherit', '--headless', '--browser', browser, '--workers', workers, 'a.spec.ts'], { cwd });
      assert.notEqual(result.code, 0);
      assert.match(result.text, /1 failed/, result.text);
      assert.match(result.text, /4 passed/, result.text);
    });
  }
}
