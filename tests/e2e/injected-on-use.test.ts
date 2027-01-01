// What ferridriver puts into a document before a test asks anything of it.
// The document tells it itself, through its title, since asking it with
// `page.evaluate` is what brings the scripts in.
import { describe, expect, test } from '@ferridriver/test';

const TELL = `<script>
  const ours = () => Object.getOwnPropertyNames(window).filter(name => name.startsWith('__fd')).join();
  onload = () => { document.title = [ours(), ...Array.from(frames, frame => frame.eval('(' + ours + ')()'))].join('|'); };
</script>`;

const FRAMES = '<iframe srcdoc="<p>one</p>"></iframe><iframe srcdoc="<script>1</script><p>two</p>"></iframe>';

// The natives are kept for the engine where that costs a page nothing.
const ALLOWED = ['', '__fdNatives'];

describe('scripts of ferridriver', () => {
  test('a document has none before anything uses them', async ({ page }) => {
    await page.route('**/quiet*', route => route.fulfill({ contentType: 'text/html', body: TELL + FRAMES }));
    await page.goto('http://127.0.0.1:47831/quiet');
    const title = await page.title();
    expect(title.split('|')).toHaveLength(3);
    for (const names of title.split('|')) expect(ALLOWED).toContain(names);
  });

  test('a document after one that used them has none either', async ({ page }) => {
    await page.route('**/quiet*', route => route.fulfill({ contentType: 'text/html', body: TELL + FRAMES }));
    await page.goto('http://127.0.0.1:47831/quiet?1');
    await page.locator('body').click();
    await page.frameLocator('iframe >> nth=0').locator('p').click();
    await page.goto('http://127.0.0.1:47831/quiet?2');
    for (const names of (await page.title()).split('|')) expect(ALLOWED).toContain(names);
  });

  test('a page that was used finds its globals as they were', async ({ page }) => {
    await page.route('**/quiet', route => route.fulfill({ contentType: 'text/html', body: '<p>one</p>' }));
    await page.goto('http://127.0.0.1:47831/quiet');
    await page.locator('p').click();
    expect(await page.evaluate(() => Object.keys(window).filter(name => name.startsWith('__fd')))).toEqual([]);
    expect(await page.evaluate(() => String(window.fetch) + String(XMLHttpRequest.prototype.send))).not.toContain('__fd');
    expect(await page.evaluate(() => String(window.fetch))).toContain('[native code]');
  });

  test('the engine works in a page that replaced what it is made of', async ({ page, browserName }) => {
    test.skip(browserName !== 'chromium', 'only there the natives are kept ahead of the page');
    await page.route('**/hostile', route => route.fulfill({
      contentType: 'text/html',
      body: `<script>
        for (const name of ['Map', 'Set', 'WeakMap', 'Node', 'Element', 'MutationObserver', 'Event', 'MouseEvent'])
          delete window[name];
        window.setTimeout = window.requestAnimationFrame = () => 0;
        Object.defineProperty(window, 'innerWidth', { value: 0 });
      </script><button onclick="this.textContent = 'done'">go</button>`,
    }));
    await page.goto('http://127.0.0.1:47831/hostile');
    await page.getByRole('button', { name: 'go' }).click();
    await expect(page.getByRole('button')).toHaveText('done');
  });
});
