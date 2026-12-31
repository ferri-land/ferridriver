import { expect, test } from '@ferridriver/test';

import { dataUrl, setBody } from './helpers/html';

const CONCEALED: Record<string, string> = {
  'display none': '<div style="display:none">SECRET</div>',
  'the hidden attribute': '<div hidden>SECRET</div>',
  'visibility hidden': '<div style="visibility:hidden">SECRET</div>',
  'no opacity': '<div style="opacity:0">SECRET</div>',
  'no font size': '<div style="font-size:0">SECRET</div>',
  'a transparent color': '<div style="color:transparent">SECRET</div>',
  'a clip': '<div style="position:absolute;clip:rect(0,0,0,0)">SECRET</div>',
  'a clip path': '<div style="clip-path:inset(50%)">SECRET</div>',
  'a box of one pixel': '<div style="position:absolute;width:1px;height:1px;overflow:hidden">SECRET</div>',
  'a place off the page': '<div style="position:absolute;left:-9999px">SECRET</div>',
  'a stylesheet rule': '<style>.x{display:none}</style><div class="x"><p>SECRET</p></div>',
  'an ancestor': '<section style="display:none"><div><p>SECRET</p></div></section>',
  'aria-hidden': '<span aria-hidden="true">SECRET</span>',
};

for (const [how, html] of Object.entries(CONCEALED)) {
  test(`markdown leaves out text concealed by ${how}`, async ({ page }) => {
    await page.goto(dataUrl(`<p>Before</p>${html}<p>After</p>`));
    const markdown = await page.markdown();
    expect(markdown).toContain('Before');
    expect(markdown).toContain('After');
    expect(markdown).not.toContain('SECRET');
  });
}

test('markdown keeps what a person sees', async ({ page }) => {
  await page.goto(
    dataUrl(`
      <h1 style="background:linear-gradient(red,blue);-webkit-background-clip:text;background-clip:text;color:transparent"><span>Gradient</span></h1>
      <div style="visibility:hidden">hidden<p style="visibility:visible">Shown again</p></div>
      <div style="display:contents"><p>Boxless</p></div>
      <div id="scroller" style="height:100px;overflow:auto"><p>Scrolled past</p><div style="height:9000px"></div><p>In view</p></div>
      <p>Above</p><div style="height:9000px"></div><p>Below</p>`),
  );
  await page.evaluate(() => {
    document.getElementById('scroller')!.scrollTop = 9000;
    window.scrollTo(0, 9000);
  });
  const markdown = await page.markdown();
  for (const text of ['Gradient', 'Shown again', 'Boxless', 'Scrolled past', 'In view', 'Above', 'Below'])
    expect(markdown).toContain(text);
  expect(markdown).not.toContain('hidden');
});

test('markdown leaves the page as it was', async ({ page }) => {
  await page.goto(dataUrl('<p>Text</p><div style="display:none">x</div>'));
  const before = await page.content();
  await page.markdown();
  expect(await page.content()).toBe(before);
});

const ARTICLE = `<nav><a href="/menu">Menu</a></nav><main><h1>Kettle</h1><p>${'It boils water. '.repeat(20)}</p>
  <p>See <a href="https://example.com/more">more</a> and <a href="https://example.com/more">again</a> <img src="https://example.com/a.png" alt="A picture"></p>
  <details><summary>Care</summary><p>Descale it.</p></details></main><footer>Copyright</footer>`;

test('main keeps what the page is about', async ({ page }) => {
  await setBody(page, ARTICLE);
  const main = await page.markdown({ main: true });
  expect(main).toContain('It boils water.');
  expect(main).not.toContain('Menu');
  expect(main).not.toContain('Copyright');
});

test('links go inline, to the end, or nowhere', async ({ page }) => {
  await setBody(page, ARTICLE);
  expect(await page.markdown()).toContain('[more](https://example.com/more) and [again](https://example.com/more)');
  const referenced = await page.markdown({ links: 'reference', main: true });
  expect(referenced).toContain('[more][1] and [again][1]');
  expect(referenced).toMatch(/\n\[1\]: https:\/\/example\.com\/more$/);
  expect(await page.markdown({ links: 'none' })).toContain('See more and again');
});

test('images and closed details are options', async ({ page }) => {
  await setBody(page, ARTICLE);
  expect(await page.markdown()).toContain('![A picture](https://example.com/a.png)');
  expect(await page.markdown({ images: false })).not.toContain('A picture');
  expect(await page.markdown()).not.toContain('Descale it.');
  expect(await page.markdown({ collapsed: true })).toContain('Descale it.');
});

test('maxChars ends the output between blocks and says so', async ({ page }) => {
  await setBody(page, Array.from({ length: 50 }, (_, i) => `<p>Paragraph number ${i} of the page.</p>`).join(''));
  const markdown = await page.markdown({ maxChars: 200 });
  expect(markdown.length).toBeLessThan(260);
  expect(markdown).toMatch(/of the page\.\n\n\[Cut here: the page goes on\]$/);
});

test('a frame of another origin is read in its place', async ({ page, baseURL }) => {
  const other = new URL(baseURL!);
  other.hostname = 'localhost';
  await page.goto('/fx/landed');
  await setBody(page, `<p>Before</p><iframe src="${other.origin}/corpus/framed.html" width="300" height="100"></iframe><p>After</p>`);
  await expect(page.frameLocator('iframe').locator('p')).toBeVisible();
  expect(await page.markdown()).toMatch(/^Before\n\nText of the framed file with a \[framed link\]\(.*\/corpus\/target\.html\)\.\n\nAfter$/);
  expect(await page.markdown({ frames: false })).toBe('Before\n\nAfter');
  const frame = page.frames().find(each => each.url().includes('framed'))!;
  expect(await frame.markdown({ links: 'none' })).toBe('Text of the framed file with a framed link.');
});

test('a locator is read as it stands in the page', async ({ page }) => {
  await setBody(page, `<div class="a"><h2>One</h2><p>First</p></div><div class="b" style="display:none"><p>SECRET</p></div>`);
  expect(await page.locator('.a').markdown()).toBe('## One\n\nFirst');
  expect(await page.locator('.b p').markdown()).toBe('');
  await expect(page.locator('.gone').markdown({ timeout: 200 })).rejects.toThrow(/Timeout 200ms/);
});

test('a script of the page is not run by reading it', async ({ page }) => {
  await setBody(page, '<p>Text</p><input value="typed"><input type="password" value="SECRET">');
  await page.evaluate(() => {
    (window as any).changes = 0;
    new MutationObserver(all => ((window as any).changes += all.length)).observe(document, { subtree: true, childList: true, attributes: true });
  });
  const markdown = await page.markdown({ main: true });
  expect(markdown).not.toContain('SECRET');
  expect(await page.evaluate(() => (window as any).changes)).toBe(0);
});
