// A function a page exposes answers to that page alone.

import { expect, test } from '@ferridriver/test';

test('two pages expose their own function under one name', async ({ context, page }) => {
  const other = await context.newPage();
  for (const one of [page, other]) await one.goto('/fx/landed');
  await page.exposeFunction('whoAmI', () => 'first');
  await other.exposeFunction('whoAmI', () => 'second');
  expect(await page.evaluate('window.whoAmI()')).toBe('first');
  expect(await other.evaluate('window.whoAmI()')).toBe('second');
  await other.close();
  expect(await page.evaluate('window.whoAmI()')).toBe('first');
});

test('two contexts expose their own binding under one name', async ({ browser, baseURL }) => {
  const contexts = await Promise.all([browser.newContext(), browser.newContext()]);
  try {
    const disposables = [];
    const pages = [];
    for (const [index, context] of contexts.entries()) {
      disposables.push(await context.exposeBinding('whichContext', () => index));
      const page = await context.newPage();
      await page.goto(`${baseURL}/fx/landed`);
      pages.push(page);
    }
    expect(await pages[0].evaluate('window.whichContext()')).toBe(0);
    expect(await pages[1].evaluate('window.whichContext()')).toBe(1);
    await disposables[1].dispose();
    expect(await pages[0].evaluate('window.whichContext()')).toBe(0);
  } finally {
    for (const context of contexts) await context.close();
  }
});

test('a page takes back a function it exposed, and has one of a name', async ({ page }) => {
  const exposed = await page.exposeFunction('twice', (n: number) => n * 2);
  expect(await page.evaluate('window.twice(4)')).toBe(8);
  await expect(page.exposeFunction('twice', () => {})).rejects.toThrow('Function "twice" has been already registered');
  await exposed.dispose();
  expect(await page.evaluate('typeof window.twice')).toBe('undefined');
  await page.exposeFunction('twice', () => 'again');
  expect(await page.evaluate('window.twice()')).toBe('again');
});

test('what an exposed function throws reaches the page', async ({ page }) => {
  await page.exposeFunction('fails', () => { throw new Error('no luck'); });
  await page.exposeFunction('throwsNull', () => { throw null; });
  const [error, nothing] = await page.evaluate(async () => {
    const thrown = (call: Promise<unknown>) => call.then(() => 'nothing', (e) => e);
    const failed = await thrown((window as any).fails());
    return [{ message: failed.message, stack: failed.stack }, await thrown((window as any).throwsNull())];
  });
  expect(error.message).toBe('no luck');
  expect(error.stack).toContain('exposed-functions.test.ts');
  expect(nothing).toBe(null);
});
