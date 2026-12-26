// An error says which call failed, on what, what was found, and where in the
// test it was made.

import { expect, test } from '@ferridriver/test';
import { setBody } from './helpers/html';

const failure = (call: Promise<unknown>) => call.then(() => new Error('it passed'), (error: Error) => error);

test('the call comes first, and the stack points at it', async ({ page }) => {
  await setBody(page, '<select></select>');
  const error = await failure(page.locator('button').click({ timeout: 200 }));
  expect(error.name).toBe('TimeoutError');
  expect(error.message).toContain("locator.click: Timeout 200ms exceeded.\nCall log:\n  - waiting for locator('button')");
  expect(error.stack).toContain('error-messages.test.ts:11');
  const missing = await failure(page.waitForSelector('nothing', { timeout: 100 }));
  expect(missing.message).toContain('page.waitForSelector: Timeout 100ms exceeded.');
  const thrown = await failure(page.mainFrame().fill('select', 'x', { timeout: 500 }));
  expect(thrown.message).toContain('frame.fill: Error: Element is not an <input>, <textarea> or [contenteditable] element\nCall log:');
});

test('the log says what the locator resolved to', async ({ page }) => {
  await setBody(page, '<button hidden>one</button><button hidden>two</button>');
  const clicked = await failure(page.click('button', { timeout: 300 }));
  expect(clicked.message).toContain('    - locator resolved to 2 elements. Proceeding with the first one: <button hidden="">one</button>');
  const waiting = failure(page.locator('button').first().waitFor({ timeout: 600 }));
  await page.waitForTimeout(200);
  await page.evaluate(() => document.querySelector('button')!.remove());
  const { message } = await waiting;
  expect(message).toContain("- waiting for locator('button').first() to be visible");
  expect(message).toMatch(/locator resolved to hidden <button.*>one<[^]*locator resolved to hidden <button.*>two</);
});

test('strict makes a selector that matches more an error', async ({ page }) => {
  await setBody(page, '<input id="a"><div><input id="b"></div>');
  await page.fill('input', 'first');
  expect(await page.locator('#a').inputValue()).toBe('first');
  for (const call of [
    () => page.fill('input', 'x', { strict: true }),
    () => page.click('input', { strict: true }),
    () => page.mainFrame().click('input', { strict: true }),
  ]) {
    const { message } = await failure(call());
    expect(message).toContain('Error: strict mode violation');
    expect(message).toContain("Call log:\n  - waiting for locator('input')");
  }
  // Neither is strict unless asked to be.
  await page.focus('input');
  await page.dispatchEvent('input', 'click');
});

test('a failed assertion carries what it compared', async ({ page }) => {
  await setBody(page, '<p>one</p>');
  const error = await expect(page.locator('p')).toHaveText(/two/, { timeout: 100 }).catch((e) => e);
  expect(error.matcherResult).toMatchObject({ name: 'toHaveText', pass: false, actual: 'one', expected: /two/, timeout: 100 });
  expect(error.matcherResult.log.join('\n')).toContain('locator resolved to <p>one</p>');
});
