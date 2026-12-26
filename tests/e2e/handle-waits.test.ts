// What the methods of an element handle wait for, and how a handle reads.

import { expect, test } from '@ferridriver/test';

test('scrollIntoViewIfNeeded() waits for a box', async ({ page }) => {
  await page.setContent('<div style="height:3000px"></div><p style="display:none">Far</p>');
  const paragraph = (await page.$('p'))!;
  await expect(paragraph.scrollIntoViewIfNeeded({ timeout: 500 })).rejects.toThrow('element is not visible');
  const scrolled = paragraph.scrollIntoViewIfNeeded();
  await page.evaluate(() => { document.querySelector('p')!.style.display = 'block'; });
  await scrolled;
  expect(await page.evaluate('scrollY')).toBeGreaterThan(1000);
});

test('scrollIntoViewIfNeeded() finds an element of display: contents', async ({ page }) => {
  await page.setContent('<div style="height:3000px"></div><p style="display:contents"><b>Far</b></p>');
  await (await page.$('p'))!.scrollIntoViewIfNeeded();
  expect(await page.evaluate('scrollY')).toBeGreaterThan(1000);
});

test('selectText() waits until the element is visible, unless forced', async ({ page }) => {
  await page.setContent('<textarea style="visibility:hidden">some text</textarea>');
  const area = (await page.$('textarea'))!;
  await expect(area.selectText({ timeout: 500 })).rejects.toThrow('element is not visible');
  await expect(page.locator('textarea').selectText({ timeout: 500 })).rejects.toThrow('element is not visible');
  await area.selectText({ force: true });
  const selected = area.selectText();
  await page.evaluate(() => { document.querySelector('textarea')!.style.visibility = 'visible'; });
  await selected;
  expect(await area.evaluate((e) => (e as HTMLTextAreaElement).selectionEnd)).toBe(9);
});

test('a wait ends when the element leaves the page', async ({ page }) => {
  await page.setContent('<p style="display:none">Text</p>');
  const paragraph = (await page.$('p'))!;
  const visible = paragraph.waitForElementState('visible').catch((e) => e);
  await page.evaluate(() => document.querySelector('p')!.remove());
  expect((await visible).message).toContain('Element is not attached to the DOM');
  await expect(paragraph.screenshot()).rejects.toThrow('Element is not attached to the DOM');
  await paragraph.waitForElementState('hidden');
});

test('ownerFrame() knows the frame of a document and of an element taken out', async ({ page }) => {
  await page.setContent('<p>Text</p><iframe srcdoc="<b>in</b>"></iframe>');
  const child = page.frames()[1];
  const root = (await child.evaluateHandle('document')).asElement()!;
  expect(await root.ownerFrame()).toBe(child);
  const paragraph = (await page.$('p'))!;
  await page.evaluate(() => document.querySelector('p')!.remove());
  expect(await paragraph.ownerFrame()).toBe(page.mainFrame());
});

test('a handle reads as what it holds', async ({ page, browserName }) => {
  const reads = async (script: string) => String(await page.evaluateHandle(script));
  expect(await reads('2')).toBe('2');
  expect(await reads('"a"')).toBe('a');
  expect(await reads('undefined')).toBe('undefined');
  expect(await reads('null')).toBe('null');
  expect(await reads('new Map()')).toContain('Map');
  if (browserName !== 'firefox') expect(await reads('window')).toBe('Window');
  await page.setContent('<p>Text</p>');
  const paragraph = await page.$('p');
  await expect.poll(() => String(paragraph)).toBe('JSHandle@<p>Text</p>');
});
