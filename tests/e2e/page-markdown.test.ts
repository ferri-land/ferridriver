import { expect, test } from '@ferridriver/test';

import { dataUrl } from './helpers/html';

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
