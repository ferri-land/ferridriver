// When the handlers of `addLocatorHandler` run, and what waits for them.

import { expect, test } from '@ferridriver/test';

const covered = `
  <button id="target" style="width:200px;height:80px" onclick="window.clicked = (window.clicked || 0) + 1">Target</button>
  <div id="overlay" style="position:fixed;inset:0;background:white">
    Overlay <button id="close" onclick="overlay.remove()">Close</button>
  </div>`;

test.beforeEach(async ({ page }) => page.setContent(covered));

test('a handler gets the very locator it was added with', async ({ page }) => {
  const overlay = page.locator('#overlay');
  let given: unknown;
  await page.addLocatorHandler(overlay, async (locator) => {
    given = locator;
    await page.locator('#close').click();
  });
  await page.locator('#target').click();
  expect(given === overlay).toBe(true);
  expect(await page.evaluate('window.clicked')).toBe(1);
});

test('an assertion and waitFor() run the handlers too', async ({ page }) => {
  let calls = 0;
  await page.addLocatorHandler(page.locator('#overlay'), async () => {
    calls++;
    await page.locator('#close').click();
  });
  await expect(page.locator('#target')).toBeVisible();
  expect(calls).toBe(1);
  await expect(page.locator('#overlay')).toHaveCount(0);

  await page.setContent(covered);
  await page.locator('#target').waitFor();
  expect(calls).toBe(2);
});

test('a forced action runs none', async ({ page }) => {
  let calls = 0;
  await page.addLocatorHandler(page.locator('#overlay'), () => { calls++; });
  await page.locator('#target').click({ force: true });
  expect(calls).toBe(0);
  expect(await page.evaluate('window.clicked')).toBeUndefined();
});

test('an action runs out of time while a handler goes on, which is not called again', async ({ page }) => {
  let calls = 0;
  let release = () => {};
  const released = new Promise<void>((resolve) => { release = resolve; });
  await page.addLocatorHandler(page.locator('#overlay'), async () => {
    calls++;
    await released;
    await page.locator('#close').click();
  });
  for (let i = 0; i < 2; i++)
    await expect(page.locator('#target').click({ timeout: 700 })).rejects.toThrow('Timeout 700ms exceeded');
  expect(calls).toBe(1);
  release();
  await page.locator('#target').click();
  expect(await page.evaluate('window.clicked')).toBe(1);
});

test('the call log tells of the handler and of what it left', async ({ page }) => {
  await page.addLocatorHandler(page.locator('#overlay'), () => {});
  const click = page.locator('#target').click({ timeout: 700 });
  await expect(click).rejects.toThrow("found locator('#overlay'), intercepting action to run the handler");
  await expect(page.locator('#target').click({ timeout: 700 })).rejects.toThrow(
    "locator handler has finished, waiting for locator('#overlay') to be hidden",
  );
});
