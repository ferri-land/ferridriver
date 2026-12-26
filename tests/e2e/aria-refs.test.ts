// A ref of an AI snapshot names the frame of its element, wherever it is used.

import { expect, test } from '@ferridriver/test';
import { setBody } from './helpers/html';

const refOf = (snapshot: string, name: string) => snapshot.match(new RegExp(`button "${name}" \\[ref=([^\\]]+)\\]`))![1];

test('a ref finds its element in a nested frame, and normalizes to the way there', async ({ page }) => {
  const inner = `<iframe srcdoc="<button>Deep</button>"></iframe>`;
  await setBody(page, `<button>Top</button><iframe srcdoc='${inner.replace(/"/g, '&quot;')}'></iframe>`);
  await expect(page.frameLocator('iframe').frameLocator('iframe').locator('button')).toBeVisible();
  const snapshot = await page.ariaSnapshot({ mode: 'ai' });
  expect(refOf(snapshot, 'Top')).toMatch(/e\d+$/);
  const deep = refOf(snapshot, 'Deep');
  expect(deep).toMatch(/^f\d+e\d+$/);
  await expect(page.getByRef(deep)).toHaveText('Deep');
  await expect(page.frameLocator().locator(`aria-ref=${deep}`)).toHaveText('Deep');
  expect((await page.getByRef(deep).normalize()).toString()).toBe(
    `locator('iframe').contentFrame().locator('iframe').contentFrame().getByRole('button', { name: 'Deep' })`,
  );
  // Taken again, a snapshot gives each element the ref it had.
  expect(refOf(await page.ariaSnapshot({ mode: 'ai' }), 'Deep')).toBe(deep);
});

test('a ref of a document that was left finds nothing in the next', async ({ page }) => {
  await page.goto('/fx/landed');
  await setBody(page, '<button>One</button>');
  const one = refOf(await page.ariaSnapshot({ mode: 'ai' }), 'One');
  await page.goto('/fx/inner');
  await setBody(page, '<button>Two</button>');
  const two = refOf(await page.ariaSnapshot({ mode: 'ai' }), 'Two');
  expect(two).not.toBe(one);
  await expect(page.getByRef(two)).toHaveText('Two');
  const error = await page.getByRef(one).normalize().catch((e) => e);
  expect(error.message).toContain(`No element matching aria-ref=${one}`);
});

test('a box in a frame of another site is measured from the page', async ({ page, baseURL }) => {
  await page.goto('/fx/landed');
  const other = baseURL!.replace('127.0.0.1', 'localhost');
  await setBody(page, `<div style="height:120px"></div>
    <iframe style="border:4px solid;padding:3px;margin-left:30px" src="${other}/fx/landed"></iframe>`);
  const inside = page.frameLocator('iframe').locator('body');
  await expect(inside).toBeVisible();
  const frame = (await page.locator('iframe').boundingBox())!;
  const own = await inside.evaluate((body) => { const { x, y } = body.getBoundingClientRect(); return { x, y }; });
  const box = (await inside.boundingBox())!;
  expect([Math.round(box.x), Math.round(box.y)]).toEqual([Math.round(frame.x + 7 + own.x), Math.round(frame.y + 7 + own.y)]);
});
