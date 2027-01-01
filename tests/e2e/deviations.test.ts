import { test, expect } from '@ferridriver/test';

test('a route takes the address of a document that is opened at a fragment', async ({ page, baseURL }) => {
  const landed = `${baseURL}/fx/landed`;
  await page.route(landed, route => route.fulfill({ contentType: 'text/html', body: '<title>routed</title>' }));
  await page.goto(`${landed}#part`);
  expect(await page.title()).toBe('routed');
  expect(page.url()).toBe(`${landed}#part`);
});

test('pages of two contexts that are open at once stay apart', async ({ browser, baseURL }) => {
  const contexts = [await browser.newContext(), await browser.newContext()];
  try {
    const pages = await Promise.all(contexts.map(context => context.newPage()));
    await Promise.all(pages.map(page => page.goto(`${baseURL}/fx/landed`)));
    await Promise.all(pages.map((page, nth) => page.evaluate(nth => { document.cookie = `who=${nth}`; }, nth)));
    expect(await Promise.all(pages.map(page => page.evaluate(() => document.cookie)))).toEqual(['who=0', 'who=1']);
    expect(contexts.map(context => context.pages().length)).toEqual([1, 1]);
    await contexts[0].close();
    expect(await pages[1].evaluate(() => document.cookie)).toBe('who=1');
  } finally {
    await Promise.all(contexts.map(context => context.close()));
  }
});

test('every frame has its name once the page is open', async ({ page, baseURL }) => {
  const names = Array.from({ length: 30 }, (_, nth) => `child-${nth}`);
  const body = names.map(name => `<iframe name="${name}" srcdoc="<p>${name}</p>"></iframe>`).join('');
  await page.route('**/fx/landed*', route => route.fulfill({ contentType: 'text/html', body }));
  await page.goto(`${baseURL}/fx/landed`);
  expect(page.frames().slice(1).map(frame => frame.name()).sort()).toEqual([...names].sort());
});
