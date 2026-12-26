import {test, expect} from '@ferridriver/test';
import { runOnceAcrossProjects } from './helpers/projects';

for (const transport of ['pipe', 'ws'] as const) {
  test(`remote renderer inherits scripts and later routes over ${transport}`, async () => {
    runOnceAcrossProjects();
    const browser = await chromium({transport}).launch({headless: true});
    try {
      const page = await browser.newPage();
      await page.addInitScript(() => { (window as any).rendererInit = 42; });
      await page.goto('http://127.0.0.1:47831/fx/landed');
      await page.evaluate(() => {
        const frame = document.createElement('iframe');
        frame.name = 'remote';
        frame.src = 'http://localhost:47831/fx/landed';
        document.body.appendChild(frame);
        return new Promise(resolve => frame.onload = resolve);
      });
      const remote = page.frame('remote');
      expect(Boolean(remote)).toBe(true);
      expect(Number(await remote!.evaluate(() => (window as any).rendererInit))).toBe(42);
      await page.exposeFunction('describeOwner', (name: string) => `owner: ${name}`);
      expect(await remote!.evaluate(() => (window as any).describeOwner('sashoush'))).toBe('owner: sashoush');
      await page.route('**/renderer-data', route => route.fulfill({body: 'sashoush'}));
      expect(await remote!.evaluate(() => fetch('/renderer-data').then(response => response.text()))).toBe('sashoush');
      await page.addInitScript(() => { (window as any).laterInit = 'sashoush'; });
      await page.evaluate(() => {
        const frame = document.querySelector('iframe[name="remote"]') as HTMLIFrameElement;
        const loaded = new Promise(resolve => frame.onload = resolve);
        frame.src = 'http://localhost:47831/fx/landed?new-document';
        return loaded;
      });
      expect(remote!.isDetached()).toBe(false);
      expect(await remote!.evaluate(() => (window as any).laterInit)).toBe('sashoush');
      expect(await remote!.evaluate(() => (window as any).describeOwner('sashoush'))).toBe('owner: sashoush');
      await page.unroute('**/renderer-data');
      expect(await remote!.evaluate(() => fetch('/fx/landed').then(response => response.status))).toBe(200);
      await remote!.evaluate(() => {
        const frame = document.createElement('iframe');
        frame.name = 'nested-remote';
        frame.src = 'http://127.0.0.1:47831/fx/landed';
        document.body.appendChild(frame);
        return new Promise(resolve => frame.onload = resolve);
      });
      const nested = page.frame('nested-remote');
      expect(Boolean(nested)).toBe(true);
      expect(Number(await nested!.evaluate(() => (window as any).rendererInit))).toBe(42);
      await page.evaluate(() => document.querySelector('iframe[name="remote"]')!.remove());
      expect(remote!.isDetached()).toBe(true);
      expect(nested!.isDetached()).toBe(true);
      await page.addInitScript(() => { (window as any).afterRemoval = true; });
      await page.route('**/after-removal', route => route.fulfill({body: 'still usable'}));
      expect(await page.evaluate(() => fetch('/after-removal').then(response => response.text()))).toBe('still usable');
    } finally {
      await browser.close();
    }
  });
}

test('a protocol session is of a page or of a frame with a process of its own', async () => {
  runOnceAcrossProjects();
  const browser = await chromium().launch({ headless: true, args: ['--site-per-process'] });
  try {
    const page = await browser.newPage();
    await page.goto('http://127.0.0.1:47831/fx/landed');
    await page.evaluate(() => {
      const add = (name: string, src: string) => {
        const frame = document.createElement('iframe');
        frame.name = name;
        frame.src = src;
        document.body.appendChild(frame);
        return new Promise(resolve => (frame.onload = resolve));
      };
      return Promise.all([add('own', 'http://localhost:47831/fx/landed'), add('shared', '/fx/landed')]);
    });
    const href = async (of: Parameters<ReturnType<typeof page.context>['newCDPSession']>[0]) => {
      const session = await page.context().newCDPSession(of);
      const { result } = (await session.send('Runtime.evaluate', { expression: 'location.origin' })) as { result: { value: string } };
      return result.value;
    };
    expect(await href(page)).toBe('http://127.0.0.1:47831');
    expect(await href(page.mainFrame())).toBe('http://127.0.0.1:47831');
    expect(await href(page.frame('own')!)).toBe('http://localhost:47831');
    await expect(href(page.frame('shared')!)).rejects.toThrow('This frame does not have a separate CDP session');
    await expect(href({} as never)).rejects.toThrow('page: expected Page or Frame');
  } finally {
    await browser.close();
  }
});

test('connectOverCDP takes the endpoint among its options', async () => {
  runOnceAcrossProjects();
  const server = await chromium().launchServer({ headless: true });
  try {
    const browser = await chromium().connectOverCDP({ endpointURL: server.wsEndpoint(), timeout: 5000 });
    expect(browser.isConnected()).toBe(true);
    await browser.close();
    await expect(chromium().connectOverCDP({} as never)).rejects.toThrow('Cannot connect over CDP without wsEndpoint.');
  } finally {
    await server.close();
  }
});
