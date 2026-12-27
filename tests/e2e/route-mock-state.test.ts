// What stateful mocks remember belongs to the browser context they are in.
import { test, expect } from '@ferridriver/test';
import type { BrowserContext, Page } from '@ferridriver/test';

const ORIGIN = 'http://127.0.0.1:47831';

const SHOP = `
machines:
  order:
    states:
      - { name: draft, on: { pay: paid } }
      - { name: paid }
mocks:
  - id: note
    match: { POST: /shop/note }
    response:
      template: '{%- set _ = store_set(key="note", value=body_json.text) -%}ok'
  - id: read-note
    match: { GET: /shop/note }
    response:
      template: '{{ store_get(key="note") }}'
  - id: pay
    match: { POST: /shop/pay }
    response:
      template: '{{ machine_fire(machine="order", event="pay", key="1") }}'
  - id: status
    match: { GET: /shop/status }
    response:
      template: '{{ machine_state(machine="order", key="1") }}'
`;

const get = (page: Page, path: string) => page.evaluate(async (path: string) => (await fetch(path)).text(), path);
const post = (page: Page, path: string, body: unknown = {}) =>
  page.evaluate(
    async ([path, body]: [string, unknown]) =>
      (await fetch(path, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) })).text(),
    [path, body] as [string, unknown],
  );

async function shop(context: BrowserContext): Promise<Page> {
  const page = await context.newPage();
  await page.routeMock({ yaml: SHOP, url: `${ORIGIN}/shop/**` });
  await page.goto(`${ORIGIN}/fx/landed`);
  return page;
}

test('two contexts do not see what the other has stored', async ({ browser }) => {
  const [ada, sam] = await Promise.all([browser.newContext(), browser.newContext()]);
  const [hers, his] = [await shop(ada), await shop(sam)];

  await post(hers, '/shop/note', { text: 'from Ada' });
  expect(await get(hers, '/shop/note')).toBe('from Ada');
  expect(await get(his, '/shop/note')).toBe('');

  await post(hers, '/shop/pay');
  expect(await get(hers, '/shop/status')).toBe('paid');
  expect(await get(his, '/shop/status')).toBe('draft');
  await Promise.all([ada.close(), sam.close()]);
});

test('the mocks of one context share what they store', async ({ browser }) => {
  const context = await browser.newContext();
  const [first, second] = [await shop(context), await shop(context)];
  await post(first, '/shop/note', { text: 'shared' });
  expect(await get(second, '/shop/note')).toBe('shared');
  await context.close();
});

test('a context gives a test the state of its mocks', async ({ browser }) => {
  const [ada, sam] = await Promise.all([browser.newContext(), browser.newContext()]);
  const [hers, his] = [await shop(ada), await shop(sam)];
  await post(hers, '/shop/pay');
  expect([ada.machine.state('order', '1'), sam.machine.state('order', '1')]).toEqual(['paid', 'draft']);
  sam.machine.set('order', '1', 'paid');
  expect(await get(his, '/shop/status')).toBe('paid');
  await Promise.all([ada.close(), sam.close()]);
});

// Both run in one worker, one after the other.
test.describe.serial('the machine of ferrimock', () => {
  const { machine } = globalThis as any;

  test('is that of the context of the test', async ({ page, context }) => {
    const { http, HttpResponse } = await import('ferrimock' as any);
    http.get(`${ORIGIN}/shop/seen`, () => HttpResponse.text(machine.state('order', '1')));
    await page.routeMock({ yaml: SHOP, url: `${ORIGIN}/shop/**` });
    await page.goto(`${ORIGIN}/fx/landed`);
    await post(page, '/shop/pay');
    expect(await get(page, '/shop/seen')).toBe('paid');
    expect(context.machine.state('order', '1')).toBe('paid');
  });

  test('stays so when another context gets mocks', async ({ page, browser }) => {
    await page.routeMock({ yaml: SHOP, url: `${ORIGIN}/shop/**` });
    const other = await browser.newContext();
    await shop(other);
    other.machine.set('order', '1', 'paid');
    expect(machine.state('order', '1')).toBe('draft');
    await other.close();
  });
});

const MUSIC = `
world:
  types: { Track: { id: string, title: string } }
  counts: { Track: 2 }
mocks:
  - id: music
    match: { url: /music }
    serve: rest
`;

test('the records of one context are not those of another', async ({ browser }) => {
  const [ada, sam] = await Promise.all([browser.newContext(), browser.newContext()]);
  const [hers, his] = [await ada.newPage(), await sam.newPage()];
  for (const page of [hers, his]) {
    await page.routeMock({ yaml: MUSIC, url: `${ORIGIN}/music/**` });
    await page.goto(`${ORIGIN}/fx/landed`);
  }
  await post(hers, '/music/tracks', { id: 'new', title: 'Hers' });
  expect([ada.world.count('Track'), sam.world.count('Track')]).toEqual([3, 2]);
  expect(ada.world.get('Track', 'new')).toMatchObject({ title: 'Hers' });
  sam.world.create('Track', { id: 'new', title: 'His' });
  expect(JSON.parse(await get(his, '/music/tracks/new'))).toMatchObject({ title: 'His' });
  expect(JSON.parse(await get(hers, '/music/tracks/new'))).toMatchObject({ title: 'Hers' });
  await Promise.all([ada.close(), sam.close()]);
});

// Both run in one worker, one after the other.
test.describe.serial('the world of ferrimock', () => {
  test('is that of the context of the test', async ({ page, context }) => {
    const { http, HttpResponse, world } = await import('ferrimock' as any);
    world.define({ Song: { id: 'string', title: 'string' } }, { counts: { Song: 1 } });
    http.get(`${ORIGIN}/music/songs`, () => HttpResponse.json(world.count('Song')));
    await page.routeMock({ url: `${ORIGIN}/music/**` });
    await page.goto(`${ORIGIN}/fx/landed`);
    context.world.create('Song', { id: 'x', title: 'Mine' });
    expect(await get(page, '/music/songs')).toBe('2');
  });

  test('begins empty in the next test', async ({ context }) => {
    const { world } = await import('ferrimock' as any);
    expect([world.types(), context.world.types()]).toEqual([[], []]);
  });
});

test('mocks answer with images that are made up', async ({ page }) => {
  await page.routeMock({
    yaml: `
mocks:
  - id: profile
    match: { GET: /made/profile }
    response: { template: '{ "avatar": "{{ fake_png_data_uri(width=32, height=16) }}" }' }
`,
    url: `${ORIGIN}/made/**`,
  });
  await page.goto(`${ORIGIN}/fx/landed`);
  const { avatar } = JSON.parse(await get(page, '/made/profile'));
  await page.setContent(`<img src="${avatar}">`);
  expect(await page.evaluate(() => [document.images[0].naturalWidth, document.images[0].naturalHeight])).toEqual([32, 16]);
});
