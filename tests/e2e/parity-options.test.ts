// Arguments and options that Playwright's own tests found to be read differently.

import { expect, test } from '@ferridriver/test';
import { mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setBody } from './helpers/html';

test('no modifiers releases a held key for the action, and leaving them out keeps it', async ({ page }) => {
  await setBody(page, `<button onclick="window.shift = event.shiftKey">go</button>`);
  const shift = async (options?: object) => {
    await page.locator('button').click(options);
    return page.evaluate(() => (window as any).shift);
  };
  await page.keyboard.down('Shift');
  expect(await shift({ modifiers: [] })).toBe(false);
  expect(await shift()).toBe(true);
  await page.keyboard.up('Shift');
});

test('selectOption() takes the option itself, and says what is wrong with others', async ({ page }) => {
  await setBody(page, `<select><option value="a">A</option><option value="b">B</option></select>
    <select><option value="c">C</option></select>`);
  const select = page.locator('select').first();
  expect(await select.selectOption((await page.$('option[value=b]'))!)).toEqual(['b']);
  const foreign = await select.selectOption((await page.$('option[value=c]'))!, { timeout: 300 }).catch((e) => e);
  expect(foreign.message).toContain('did not find some options');
  const wrong = await select.selectOption({ value: 12 } as any).catch((e) => e);
  expect(wrong.message).toContain('options[0].value: expected string, got number');
});

test('a screenshot takes its type from the file name', async ({ page }) => {
  await setBody(page, '<p>text</p>');
  const dir = mkdtempSync(join(tmpdir(), 'ferridriver-'));
  await page.screenshot({ path: join(dir, 'a.JPG') });
  expect([...readFileSync(join(dir, 'a.JPG')).subarray(0, 3)]).toEqual([255, 216, 255]);
  await page.screenshot({ path: join(dir, 'b.png'), type: 'jpeg' });
  expect([...readFileSync(join(dir, 'b.png')).subarray(0, 3)]).toEqual([255, 216, 255]);
  const error = await page.screenshot({ path: join(dir, 'c.txt') }).catch((e) => e);
  expect(error.message).toContain('path: unsupported mime type "text/plain"');
});

test('a full page screenshot of a document without a body', async ({ page }) => {
  await page.route('**/drawing.svg', (route) =>
    route.fulfill({ contentType: 'image/svg+xml', body: '<svg xmlns="http://www.w3.org/2000/svg" width="800" height="1500"/>' }));
  await page.goto('/drawing.svg');
  const png = await page.screenshot({ fullPage: true, scale: 'css' });
  expect(png.readUInt32BE(20)).toBe(1500);
});

test('an exposed function is given and gives what evaluate() would', async ({ page }) => {
  let given: any[] = [];
  await page.exposeFunction('swap', (...args: any[]) => ((given = args), args.reverse()));
  const answer = await page.evaluate(async () => {
    const loop: any = { name: 'loop' };
    loop.self = loop;
    const [when, bytes, back] = await (window as any).swap(loop, new Float32Array([0.5, 1.5]), new Date(5));
    return [when instanceof Date, when.getTime(), bytes.constructor.name, back.self === back];
  });
  expect(answer).toEqual([true, 5, 'Float32Array', true]);
  const [when, bytes, loop] = given;
  expect(when).toBeInstanceOf(Date);
  expect([...bytes]).toEqual([0.5, 1.5]);
  expect(loop.self).toBe(loop);
});

test('what a page calls because of an action was called before the action ends', async ({ page }) => {
  const seen: string[] = [];
  await page.exposeFunction('saw', (what: string) => { seen.push(what); });
  await setBody(page, `<input id="a" onfocus="saw('focus')" onblur="saw('blur')"><input id="b">
    <input type="file" oninput="saw('input')" onchange="saw('change')">`);
  await page.locator('#a').focus();
  expect(seen).toEqual(['focus']);
  await page.locator('#b').focus();
  expect(seen).toEqual(['focus', 'blur']);
  await (await page.$('[type=file]'))!.setInputFiles({ name: 'a.txt', mimeType: 'text/plain', buffer: Buffer.from('a') });
  expect(seen).toEqual(['focus', 'blur', 'input', 'change']);
});

test('an element with display: contents is scrolled to and clicked where its content is', async ({ page }) => {
  await setBody(page, `<div style="height:2000px"></div>
    <div>text <button style="display:contents" onclick="window.clicked = true">click me</button></div>`);
  await page.getByText('click me').click();
  expect(await page.evaluate(() => (window as any).clicked)).toBe(true);
});

test('a second argument of a page function, a bad header and a second referer are refused', async ({ page }) => {
  for (const call of [
    () => (page as any).evaluate(() => 1, 1, 2),
    () => (page as any).$eval('body', () => 1, 1, 2),
  ]) expect((await call().catch((e: Error) => e)).message).toContain('Too many arguments');
  const header = await page.setExtraHTTPHeaders({ foo: 1 } as any).catch((e) => e);
  expect(header.message).toContain('Expected value of header "foo" to be String, but "number" is found.');
  await page.setExtraHTTPHeaders({ referer: 'http://one.test/' });
  const twice = await page.goto('/fx/landed', { referer: 'http://two.test/' }).catch((e) => e);
  expect(twice.message).toContain('"referer" is already specified as extra HTTP header');
  await page.setExtraHTTPHeaders({});
});

test('focus and blur wait for as long as they are told', async ({ page }) => {
  await setBody(page, '<input id="a"><input id="b">');
  for (const [name, call] of Object.entries({
    'locator.focus': () => page.locator('#none').focus({ timeout: 100 }),
    'locator.blur': () => page.locator('#none').blur({ timeout: 100 }),
    'page.focus': () => page.focus('#none', { timeout: 100 }),
    'frame.focus': () => page.mainFrame().focus('#none', { timeout: 100 }),
  })) {
    const error = await call().then(() => new Error('it passed'), (error: Error) => error);
    expect(error.message).toContain(`${name}: Timeout 100ms exceeded.`);
  }
  await expect(page.focus('input', { strict: true })).rejects.toThrow('strict mode violation');
  await page.focus('input');
  expect(await page.evaluate(() => document.activeElement!.id)).toBe('a');
  await page.evaluate(() => setTimeout(() => (document.querySelector('#b')!.id = 'late'), 200));
  await page.locator('#late').focus();
  expect(await page.evaluate(() => document.activeElement!.id)).toBe('late');
  await page.locator('#late').blur();
  expect(await page.evaluate(() => document.activeElement === document.body)).toBe(true);
});
