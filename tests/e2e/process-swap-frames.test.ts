// Another process numbers its frames and worlds afresh, and what was known of
// the last page's frames must not pass for them.
import { test, expect } from '@ferridriver/test';

const OTHER = 'http://localhost:47831';

test('a frame of a page that changed processes runs scripts of its own', async ({ page }) => {
  const sites = ['http://127.0.0.1:47831', OTHER];
  for (let i = 0; i < 6; i++) {
    await page.goto(`${sites[i % 2]}/fx/inner?${i}`);
    await page.evaluate(async (i: number) => {
      const frame = document.createElement('iframe');
      frame.srcdoc = `<button>of ${i}</button>`;
      const loaded = new Promise(done => (frame.onload = done));
      document.body.append(frame);
      await loaded;
    }, i);
    const child = page.frames()[1];
    expect(await child.locator('button').textContent()).toBe(`of ${i}`);
    expect(await child.evaluate(() => document.body.textContent)).toBe(`of ${i}`);
  }
});

test('the main frame stays itself on another site', async ({ page }) => {
  await page.goto('http://127.0.0.1:47831/fx/inner');
  const main = page.mainFrame();
  let sender: unknown;
  let navigated: unknown;
  page.on('request', request => {
    if (request.url() === `${OTHER}/fx/inner?main`) sender = request.frame();
  });
  page.on('framenavigated', frame => (navigated = frame));
  await page.goto(`${OTHER}/fx/inner?main`);
  expect(page.mainFrame()).toBe(main);
  expect(sender).toBe(main);
  expect(navigated).toBe(main);
  expect(main.isDetached()).toBe(false);
  expect(main.parentFrame()).toBe(null);
  expect(main.url()).toBe(`${OTHER}/fx/inner?main`);
  expect(await main.evaluate(() => location.href)).toBe(`${OTHER}/fx/inner?main`);
  await main.setContent('<iframe srcdoc="<p>inner</p>"></iframe><button>go</button>');
  expect(await main.locator('button').textContent()).toBe('go');
  expect(main.childFrames().length).toBe(1);
  expect(main.childFrames()[0].parentFrame()).toBe(main);
});
