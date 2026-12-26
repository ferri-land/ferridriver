// A `URLPattern` and a predicate wherever a URL is matched.

import { expect, test } from '@ferridriver/test';

test.beforeEach(async ({ page }) => { await page.goto('/fx/landed'); });

test('toHaveURL() takes a predicate and a pattern', async ({ page }) => {
  await expect(page).toHaveURL((url) => url.pathname === '/fx/landed');
  await expect(page).not.toHaveURL((url) => url.pathname === '/other');
  await expect(page).toHaveURL(new URLPattern({ pathname: '/fx/:page' }));
  await expect(page).not.toHaveURL(new URLPattern({ pathname: '/other' }));

  const failed = await expect(page).toHaveURL(() => false, { timeout: 300 }).catch((e) => e);
  expect(failed.message).toContain('expect(page).toHaveURL(expected) failed');
  expect(failed.message).toContain('Expected: predicate to succeed');
  expect(failed.message).toContain('/fx/landed"');
});

test('waitForNavigation() asks its predicate', async ({ page }) => {
  const navigated = page.waitForNavigation({ url: (url) => url.searchParams.get('step') === '2' });
  await page.goto('/fx/landed?step=1');
  await page.goto('/fx/landed?step=2');
  expect((await navigated)!.url()).toContain('step=2');
});

test('a route is added and taken away with a pattern', async ({ page }) => {
  const pattern = new URLPattern({ pathname: '/fx/mocked' });
  await page.route(pattern, (route) => route.fulfill({ body: 'mocked' }));
  const read = () => page.evaluate(() => fetch('/fx/mocked').then((r) => r.text()));
  expect(await read()).toBe('mocked');
  await page.unroute(pattern);
  expect(await read()).not.toBe('mocked');
});

test('page.frame() matches its url as other urls are matched', async ({ page, baseURL }) => {
  await page.setContent(`<iframe src="${baseURL}/fx/landed?inner"></iframe>`);
  expect(page.frame({ url: /\?inner$/ })).toBe(page.frames()[1]);
  expect(page.frame({ url: /nowhere/ })).toBeNull();
});
