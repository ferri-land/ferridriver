// What a failed `toMatchAriaSnapshot()` says.

import { expect, test } from '@ferridriver/test';

const failure = async (assertion: Promise<void>): Promise<string> =>
  assertion.then(() => 'passed', (error: Error) => error.message);

test('the tree that was there, against the template', async ({ page }) => {
  await page.setContent('<h1>title</h1><button>Go</button>');
  const message = await failure(expect(page).toMatchAriaSnapshot(`
    - heading "other"
    - button "Go"
  `, { timeout: 300 }));
  expect(message).toContain('expect(page).toMatchAriaSnapshot(expected) failed');
  expect(message).toContain('- - heading "other"\n+ - heading "title" [level=1]\n  - button "Go"');
  expect(message).toContain('Timeout: 300ms');
  expect(await failure(expect(page.locator('h1')).toMatchAriaSnapshot('- list', { timeout: 300 })))
    .toContain("expect(locator).toMatchAriaSnapshot(expected) failed\n\nLocator:  locator('h1')");
});

test('a template that is not one fails at once', async ({ page }) => {
  await page.setContent('<h1>title</h1>');
  const started = Date.now();
  expect(await failure(expect(page).toMatchAriaSnapshot('heading "title"'))).toContain(
    'Error: Aria snapshot must be a YAML sequence, elements starting with " -"',
  );
  expect(await failure(expect(page).toMatchAriaSnapshot('- heading "title'))).toContain('Unterminated string');
  expect(Date.now() - started).toBeLessThan(4000);
});
