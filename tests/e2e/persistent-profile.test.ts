import { test, expect } from '@ferridriver/test';
import { readdir } from 'node:fs/promises';

test('a persistent profile keeps its localStorage after the browser closes', async ({ browser, browserName, baseURL }, info) => {
  // Both closes are graceful: the browser writes the profile out before it
  // exits. Under the full suite on macOS that exit alone measured 12-16s
  // per close, against well under a second when the test runs by itself.
  test.slow();
  const type = browser.browserType();
  const profile = info.outputPath('profile');
  const value = `sashoush-${crypto.randomUUID()}`;
  let context = await type.launchPersistentContext(profile, { headless: true });
  try {
    const page = await context.newPage();
    await page.goto(`${baseURL}/fx/landed`);
    await page.evaluate((value: string) => {
      localStorage.setItem('profile-owner', value);
      document.cookie = `profile-owner=${value}; max-age=3600`;
    }, value);
  } finally {
    await context.close();
  }
  expect((await readdir(profile)).length).toBeGreaterThan(0);
  context = await type.launchPersistentContext(profile, { headless: true });
  try {
    const page = await context.newPage();
    await page.goto(`${baseURL}/fx/landed`);
    expect(await page.evaluate(() => document.cookie)).toContain(`profile-owner=${value}`);
    // Lightpanda writes only the cookies of a profile.
    if (browserName !== 'lightpanda') {
      expect(await page.evaluate(() => localStorage.getItem('profile-owner'))).toBe(value);
    }
  } finally {
    await context.close();
  }
  expect((await readdir(profile)).length).toBeGreaterThan(0);
});

test('an empty profile path is a profile of its own each time', async ({ browser, baseURL }) => {
  test.slow();
  const type = browser.browserType();
  for (const turn of ['first', 'second']) {
    const context = await type.launchPersistentContext('', { headless: true });
    try {
      const page = context.pages()[0] ?? await context.newPage();
      await page.goto(`${baseURL}/fx/landed`);
      expect(await page.evaluate(() => localStorage.getItem('left')), turn).toBeNull();
      await page.evaluate(() => localStorage.setItem('left', 'here'));
    } finally {
      await context.close();
    }
  }
});

test('a popup of a kept profile is announced and has the options of its context', async ({ browser, baseURL }, info) => {
  test.slow();
  const type = browser.browserType();
  const context = await type.launchPersistentContext(info.outputPath('profile'), { headless: true, userAgent: 'sashoush/1.0' });
  try {
    const page = await context.newPage();
    await page.goto(`${baseURL}/fx/landed`);
    const [popup, listed] = await Promise.all([
      page.waitForEvent('popup'),
      context.waitForEvent('page'),
      page.evaluate(() => { window.open('/fx/landed?popup'); }),
    ]);
    expect(listed).toBe(popup);
    expect(await popup.opener()).toBe(page);
    await popup.waitForLoadState();
    expect(popup.url()).toBe(`${baseURL}/fx/landed?popup`);
    expect(await popup.evaluate(() => navigator.userAgent)).toBe('sashoush/1.0');
    expect(context.pages()).toContain(popup);
  } finally {
    await context.close();
  }
});
