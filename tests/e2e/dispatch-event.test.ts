// `dispatchEvent` finds its element and tells it in one go, and makes the
// events a page would get.

import { expect, test } from '@ferridriver/test';

test('the element is told before the page can take it away', async ({ page, playwright }) => {
  await playwright.selectors.register('goneAtOnce', () => ({
    query(root: Document, selector: string) {
      const found = root.querySelector(selector);
      if (found) Promise.resolve().then(() => found.remove());
      return found;
    },
    queryAll(root: Document, selector: string) {
      const found = Array.from(root.querySelectorAll(selector));
      for (const element of found) Promise.resolve().then(() => element.remove());
      return found;
    },
  }));
  await page.setContent(`<div onclick="window.told = this.isConnected">target</div>`);
  await page.dispatchEvent('goneAtOnce=div', 'click');
  expect(await page.evaluate(() => (window as any).told)).toBe(true);
});

test('a motion event carries its readings', async ({ page }) => {
  await page.goto('/fx/landed');
  await page.evaluate(() => {
    addEventListener('devicemotion', (event) => {
      // Chromium without a sensor sends an event of its own, with no readings.
      if (event.isTrusted) return;
      (window as any).read = { x: event.acceleration!.x, beta: event.rotationRate!.beta, interval: event.interval };
    });
  });
  await page.locator('html').dispatchEvent('devicemotion', {
    acceleration: { x: 10, y: 20, z: 30 },
    accelerationIncludingGravity: { x: 1, y: 2, z: 3 },
    rotationRate: { alpha: 5, beta: 6, gamma: 7 },
    interval: 16,
  });
  expect(await page.evaluate(() => (window as any).read)).toEqual({ x: 10, beta: 6, interval: 16 });
});

test('a handle of another document is refused by name', async ({ page }) => {
  await page.setContent(`<iframe srcdoc="<div>inside</div>"></iframe>`);
  const outside = await page.evaluateHandle(() => new DataTransfer());
  const inside = page.frameLocator('iframe').locator('div');
  await expect(inside.dispatchEvent('drop', { dataTransfer: outside }))
    .rejects.toThrow('JSHandles can be evaluated only in the context they were created!');
});
