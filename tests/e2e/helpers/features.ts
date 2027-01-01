// One probe for each thing that a browser may lack: it asks for the feature and answers whether the
// page, or the server behind it, saw the effect. A probe never reads what the browser is said to have.

import { createServer } from 'node:http';
import type { Browser, BrowserContext, Page } from '@ferridriver/test';

export interface Probed {
  browser: Browser;
  browserName: string;
  context: BrowserContext;
  page: Page;
  /** The server that probes load their pages from. */
  base: string;
  /** A WebSocket that sends back what it gets. */
  echo: string;
  /** What that server was asked, by path. */
  asked: Map<string, Record<string, string | string[] | undefined>>;
  /** A page in a context of its own, which is closed after the probe. */
  fresh(options?: Record<string, unknown>): Promise<Page>;
}

type Probe = (probed: Probed) => Promise<boolean>;

const matches = (page: Page, query: string) => page.evaluate(q => matchMedia(q).matches, query);

const media =
  (option: string, value: string, query: string): Probe =>
  async ({ page }) => {
    await page.emulateMedia({ [option]: value });
    return matches(page, query);
  };

const worker = async (page: Page) => {
  const [started] = await Promise.all([
    page.waitForEvent('worker', { timeout: 2000 }),
    page.evaluate(() => void ((window as any).kept = new Worker('/worker.js'))),
  ]);
  return started;
};

export async function serve() {
  const asked: Probed['asked'] = new Map();
  const server = createServer((request, response) => {
    const path = (request.url ?? '/').split('?')[0];
    asked.set(path, request.headers);
    const html = (body: string, headers: Record<string, string> = {}) => {
      response.writeHead(200, { 'content-type': 'text/html', ...headers });
      response.end(`<!doctype html><title>${path}</title>${body}`);
    };
    if (path === '/login') {
      const allowed = request.headers.authorization === `Basic ${btoa('sashoush:secret')}`;
      response.writeHead(allowed ? 200 : 401, { 'content-type': 'text/html', 'www-authenticate': 'Basic realm="acme"' });
      response.end(allowed ? 'let in' : 'kept out');
    } else if (path === '/worker.js') {
      response.writeHead(200, { 'content-type': 'text/javascript' });
      response.end('self.answer = 42; self.onmessage = () => self.postMessage(self.answer);');
    } else if (path === '/service-worker.js') {
      response.writeHead(200, { 'content-type': 'text/javascript' });
      response.end('self.answer = 42;');
    } else if (path === '/file.txt') {
      response.writeHead(200, { 'content-type': 'text/plain', 'content-disposition': 'attachment; filename="file.txt"' });
      response.end('downloaded');
    } else if (path === '/slow.bin') {
      response.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': 'attachment; filename="slow.bin"', 'content-length': '1000000' });
      response.write('x'.repeat(1000));
      // A browser may tell of a download only when it has all of it.
      setTimeout(() => response.end('x'.repeat(999_000)), 2500);
    } else if (path === '/csp') {
      html('<p>strict</p>', { 'content-security-policy': "script-src 'none'" });
    } else if (path === '/scripted') {
      html('<p id=p>without</p><script>document.getElementById("p").textContent = "with"</script>');
    } else {
      html('<button id=b>press</button><input id=i><input id=f type=file><p>text</p><div style="height:3000px"></div><p id=end>end</p>');
    }
  });
  await new Promise<void>(resolve => server.listen(0, '127.0.0.1', () => resolve()));
  return { server, asked, base: `http://127.0.0.1:${(server.address() as { port: number }).port}` };
}

const size = (image: Uint8Array) => {
  const view = new DataView(image.buffer, image.byteOffset);
  return { width: view.getUint32(16), height: view.getUint32(20) };
};

export const probes: Record<string, Probe> = {
  navigation: async ({ page, base }) => (await page.goto(`${base}/next`))?.status() === 200,
  history: async ({ page, base }) => {
    await page.goto(`${base}/second`);
    await page.goBack();
    return page.url() === `${base}/`;
  },
  evaluate: async ({ page }) => (await page.evaluate(() => 6 * 7)) === 42,
  frames: async ({ page }) => {
    await page.setContent('<iframe srcdoc="<b id=inner>in</b>"></iframe>');
    return (await page.frameLocator('iframe').locator('#inner').textContent()) === 'in';
  },
  content: async ({ page }) => (await page.content()).includes('<button'),
  locators: async ({ page }) => (await page.locator('#b').textContent()) === 'press',
  accessibility: async ({ page }) => (await page.ariaSnapshot()).includes('button "press"'),

  'input.mouse': async ({ page }) => {
    await page.evaluate(() => document.getElementById('b')!.addEventListener('click', event => (document.title = String(event.isTrusted))));
    await page.locator('#b').click();
    return (await page.title()) === 'true';
  },
  'input.secondaryButton': async ({ page }) => {
    await page.evaluate(() => document.getElementById('b')!.addEventListener('mousedown', event => (document.title = String(event.button))));
    await page.locator('#b').click({ button: 'right' });
    return (await page.title()) === '2';
  },
  'input.wheel': async ({ page }) => {
    await page.mouse.move(50, 50);
    await page.mouse.wheel(0, 200);
    for (let n = 0; n < 20; n++) {
      if ((await page.evaluate(() => scrollY)) > 0) return true;
      await page.waitForTimeout(50);
    }
    return false;
  },
  'input.keyboard': async ({ page }) => {
    await page.locator('#i').focus();
    await page.keyboard.type('abc');
    return (await page.locator('#i').inputValue()) === 'abc';
  },
  'input.touch': async ({ fresh, base }) => {
    const page = await fresh({ hasTouch: true });
    await page.goto(`${base}/`);
    await page.evaluate(() => document.getElementById('b')!.addEventListener('touchstart', () => (document.title = 'touched')));
    await page.locator('#b').tap();
    return (await page.title()) === 'touched';
  },
  'input.files': async ({ page }) => {
    await page.locator('#f').setInputFiles({ name: 'a.txt', mimeType: 'text/plain', buffer: Buffer.from('hello') });
    return (await page.evaluate(async () => (document.getElementById('f') as HTMLInputElement).files![0].text())) === 'hello';
  },
  fileChooser: async ({ page }) => {
    const opened = page.waitForEvent('filechooser', { timeout: 2000 });
    await Promise.all([opened, page.locator('#f').click()]);
    return !!(await opened);
  },
  dialogs: async ({ page }) => {
    const answered = new Promise<void>((resolve, reject) => {
      page.once('dialog', dialog => void dialog.accept('typed').then(resolve, reject));
    });
    const [typed] = await Promise.all([page.evaluate(() => prompt('name?')), answered]);
    return typed === 'typed';
  },
  popups: async ({ page, base }) => {
    const opened = page.waitForEvent('popup', { timeout: 2000 });
    await Promise.all([opened, page.evaluate(url => void window.open(url), `${base}/popup`)]);
    const popup = await opened;
    await popup.waitForLoadState();
    const at = popup.url();
    await popup.close();
    return at === `${base}/popup`;
  },
  contexts: async ({ fresh, page, base }) => {
    await page.goto(`${base}/`);
    await page.evaluate(() => (document.cookie = 'where=here'));
    const other = await fresh();
    await other.goto(`${base}/`);
    return (await other.evaluate(() => document.cookie)) === '';
  },
  initScripts: async ({ page, base }) => {
    await page.addInitScript(() => ((window as any).early = document.readyState));
    await page.goto(`${base}/`);
    return (await page.evaluate(() => (window as any).early)) === 'loading';
  },
  bindings: async ({ page }) => {
    await page.exposeFunction('double', (n: number) => n * 2);
    return (await page.evaluate(() => (window as any).double(21))) === 42;
  },
  console: async ({ page }) => {
    const logged = page.waitForEvent('console', { timeout: 2000 });
    await page.evaluate(() => console.log('said'));
    return (await logged).text() === 'said';
  },
  workers: async ({ page }) => {
    return (await worker(page)).url().endsWith('/worker.js');
  },
  'workers.evaluate': async ({ page }) => {
    const started = await worker(page);
    for (let n = 0; n < 20; n++) {
      if ((await started.evaluate(() => (self as any).answer)) === 42) return true;
      await page.waitForTimeout(50);
    }
    return false;
  },
  serviceWorkers: async ({ page, context }) => {
    const [worker] = await Promise.all([
      context.waitForEvent('serviceworker', { timeout: 3000 }),
      page.evaluate(() => void navigator.serviceWorker?.register('/service-worker.js')),
    ]);
    return worker.url().endsWith('/service-worker.js');
  },
  'serviceWorkers.block': async ({ fresh, base }) => {
    const page = await fresh({ serviceWorkers: 'block' });
    await page.goto(`${base}/`);
    return page.evaluate(() =>
      navigator.serviceWorker ? navigator.serviceWorker.register('/service-worker.js').then(() => false, () => true) : true,
    );
  },
  crashes: async ({ fresh, base, browserName }) => {
    const page = await fresh();
    await page.goto(`${base}/`);
    const crashed = page.waitForEvent('crash', { timeout: 3000 });
    page.goto(browserName === 'firefox' ? 'about:crashcontent' : 'chrome://crash').catch(() => null);
    return !!(await crashed);
  },

  'network.events': async ({ page, base }) => {
    const seen = page.waitForEvent('response', { timeout: 2000 });
    await page.evaluate(() => void fetch('/fetched'));
    return (await seen).url() === `${base}/fetched`;
  },
  'network.bodies': async ({ page, base }) => {
    const response = await page.goto(`${base}/`);
    return (await response!.text()).includes('press');
  },
  'network.webSockets': async ({ page, echo }) => {
    const [socket] = await Promise.all([
      page.waitForEvent('websocket', { timeout: 2000 }),
      page.evaluate(url => {
        (window as any).opened = new Promise(resolve => {
          const socket = new WebSocket(url);
          socket.onopen = () => resolve(socket);
        });
      }, echo),
    ]);
    const [frame] = await Promise.all([
      socket.waitForEvent('framereceived', { timeout: 2000 }),
      page.evaluate(async () => (await (window as any).opened).send('sent')),
    ]);
    return frame.payload === 'sent';
  },
  route: async ({ page, base }) => {
    await page.route('**/mocked', route => route.fulfill({ body: 'mocked' }));
    return (await page.evaluate(url => fetch(url).then(answer => answer.text()), `${base}/mocked`)) === 'mocked';
  },
  headers: async ({ page, base, asked }) => {
    await page.setExtraHTTPHeaders({ 'x-acme': 'yes' });
    await page.goto(`${base}/headers`);
    return asked.get('/headers')?.['x-acme'] === 'yes';
  },
  offline: async ({ page, context }) => {
    await context.setOffline(true);
    const reached = await page.evaluate(() => fetch('/offline').then(() => true, () => false));
    await context.setOffline(false);
    return !reached;
  },
  httpCredentials: async ({ fresh, base }) => {
    const page = await fresh({ httpCredentials: { username: 'sashoush', password: 'secret' } });
    return (await page.goto(`${base}/login`))?.status() === 200;
  },
  'proxy.context': async ({ browser }) => {
    const used: string[] = [];
    const proxy = createServer((request, response) => {
      used.push(request.url ?? '');
      response.end('proxied');
    });
    await new Promise<void>(resolve => proxy.listen(0, '127.0.0.1', () => resolve()));
    try {
      const server = `http://127.0.0.1:${(proxy.address() as { port: number }).port}`;
      const context = await browser.newContext({ proxy: { server } });
      try {
        const page = await context.newPage();
        await page.goto('http://acme.example.com/');
        return used.some(url => url.includes('acme.example.com'));
      } finally {
        await context.close();
      }
    } finally {
      proxy.close();
    }
  },
  cookies: async ({ page, context, base }) => {
    await context.addCookies([{ name: 'kept', value: 'yes', url: base }]);
    return (await page.evaluate(() => document.cookie)).includes('kept=yes') && (await context.cookies()).some(cookie => cookie.name === 'kept');
  },
  'cookies.anyDomain': async ({ context }) => {
    await context.addCookies([{ name: 'far', value: 'yes', url: 'https://example.com/' }]);
    return (await context.cookies('https://example.com/')).some(cookie => cookie.name === 'far');
  },
  storage: async ({ page, context, base }) => {
    await page.evaluate(() => localStorage.setItem('kept', 'yes'));
    return (await context.storageState()).origins.some((origin: any) => origin.origin === base);
  },
  downloads: async ({ page }) => {
    const started = page.waitForEvent('download', { timeout: 3000 });
    await page.evaluate(() => {
      const link = document.createElement('a');
      link.href = '/file.txt';
      document.body.append(link);
      link.click();
    });
    return (await (await started).failure()) === null;
  },
  'downloads.cancel': async ({ page }) => {
    const started = page.waitForEvent('download', { timeout: 6000 });
    await page.evaluate(() => {
      const link = document.createElement('a');
      link.href = '/slow.bin';
      document.body.append(link);
      link.click();
    });
    const download = await started;
    await download.cancel();
    return (await download.failure()) !== null;
  },
  permissions: async ({ fresh, base }) => {
    const page = await fresh({ permissions: ['geolocation'] });
    await page.goto(`${base}/`);
    return (await page.evaluate(() => navigator.permissions.query({ name: 'geolocation' }).then(answer => answer.state))) === 'granted';
  },
  geolocation: async ({ fresh, base }) => {
    const page = await fresh({ permissions: ['geolocation'], geolocation: { latitude: 52.5, longitude: 13.4 } });
    await page.goto(`${base}/`);
    const at = await page.evaluate(
      () => new Promise(resolve => navigator.geolocation.getCurrentPosition(found => resolve(found.coords.latitude), () => resolve(null), { timeout: 2000 })),
    );
    return at === 52.5;
  },
  userAgent: async ({ fresh, base, asked }) => {
    const page = await fresh({ userAgent: 'acme/1' });
    await page.goto(`${base}/agent`);
    return (await page.evaluate(() => navigator.userAgent)) === 'acme/1' && asked.get('/agent')?.['user-agent'] === 'acme/1';
  },
  locale: async ({ fresh, base }) => {
    const page = await fresh({ locale: 'de-DE' });
    await page.goto(`${base}/`);
    return (await page.evaluate(() => navigator.language)) === 'de-DE';
  },
  timezone: async ({ fresh, base }) => {
    const page = await fresh({ timezoneId: 'Asia/Tokyo' });
    await page.goto(`${base}/`);
    return (await page.evaluate(() => new Date().getTimezoneOffset())) === -540;
  },
  javaScriptEnabled: async ({ fresh, base }) => {
    const page = await fresh({ javaScriptEnabled: false });
    await page.goto(`${base}/scripted`);
    return (await page.content()).includes('>without<');
  },
  bypassCSP: async ({ fresh, base }) => {
    const page = await fresh({ bypassCSP: true });
    await page.goto(`${base}/csp`);
    await page.addScriptTag({ content: 'document.title = "ran"' });
    return (await page.title()) === 'ran';
  },
  'navigation.referer': async ({ page, base, asked }) => {
    await page.goto(`${base}/referred`, { referer: 'https://example.com/' });
    return asked.get('/referred')?.referer === 'https://example.com/';
  },
  'close.beforeUnload': async ({ fresh, base }) => {
    const page = await fresh();
    await page.goto(`${base}/`);
    await page.evaluate(() => window.addEventListener('beforeunload', event => event.preventDefault()));
    await page.locator('#b').click();
    const [dialog] = await Promise.all([page.waitForEvent('dialog', { timeout: 3000 }), page.close({ runBeforeUnload: true })]);
    const kind = dialog.type();
    await dialog.accept();
    return kind === 'beforeunload';
  },

  screenshot: async ({ page }) => size(await page.screenshot()).width > 0,
  'screenshot.fullPage': async ({ page }) => size(await page.screenshot({ fullPage: true })).height > 2900,
  'screenshot.omitBackground': async ({ page }) => {
    await page.setContent('<style>body{margin:0}</style>');
    const [opaque, clear] = [await page.screenshot(), await page.screenshot({ omitBackground: true })];
    return !opaque.equals(clear);
  },
  viewport: async ({ page }) => {
    await page.setViewportSize({ width: 640, height: 480 });
    return (await page.evaluate(() => `${innerWidth}x${innerHeight}`)) === '640x480';
  },
  'viewport.device': async ({ fresh, base }) => {
    const page = await fresh({ viewport: { width: 400, height: 700 }, deviceScaleFactor: 3 });
    await page.goto(`${base}/`);
    return (await page.evaluate(() => devicePixelRatio)) === 3;
  },
  'viewport.mobile': async ({ fresh, base }) => {
    const page = await fresh({ viewport: { width: 400, height: 700 }, isMobile: true });
    await page.goto(`${base}/`);
    // 980 pixels wide, as a page that says nothing of its width is on a phone.
    return (await page.evaluate(() => innerWidth)) > 900;
  },
  'viewport.screen': async ({ fresh, base }) => {
    const page = await fresh({ viewport: { width: 400, height: 300 }, screen: { width: 1111, height: 888 } });
    await page.goto(`${base}/`);
    return (await page.evaluate(() => `${screen.width}x${screen.height}`)) === '1111x888';
  },
  'media.print': media('media', 'print', 'print'),
  'media.colorScheme': media('colorScheme', 'dark', '(prefers-color-scheme: dark)'),
  'media.reducedMotion': media('reducedMotion', 'reduce', '(prefers-reduced-motion: reduce)'),
  'media.forcedColors': media('forcedColors', 'active', '(forced-colors: active)'),
  'media.contrast': media('contrast', 'more', '(prefers-contrast: more)'),
  screencast: async ({ page }) => {
    let frames = 0;
    await page.screencast.start({ onFrame: () => void frames++ } as any);
    for (let n = 0; n < 20 && !frames; n++) {
      await page.evaluate(n => void (document.body.style.background = n % 2 ? 'red' : 'blue'), n);
      await page.waitForTimeout(100);
    }
    await page.screencast.stop();
    return frames > 0;
  },

  pdf: async ({ page }) => (await page.pdf()).subarray(0, 4).toString() === '%PDF',
  'pdf.pages': async ({ page }) => {
    await page.setContent('<p>one</p><p style="break-before:page">two</p><p style="break-before:page">three</p>');
    const pages = (pdf: Buffer) => pdf.toString('latin1').match(/\/Type\s*\/Page\b/g)?.length;
    return pages(await page.pdf({ pageRanges: '2' })) === 1 && pages(await page.pdf()) === 3;
  },
  tracing: async ({ page, base }) => {
    await page.startTracing();
    await page.goto(`${base}/`);
    return (await page.stopTracing()).length > 0;
  },
  coverage: async ({ page, base }) => {
    await page.coverage.startJSCoverage();
    await page.goto(`${base}/scripted`);
    return (await page.coverage.stopJSCoverage()).length > 0;
  },
  'session.cdp': async ({ context, page }) => {
    const session = await context.newCDPSession(page);
    const answer: any = await session.send('Runtime.evaluate', { expression: '6 * 7', returnByValue: true });
    return answer.result.value === 42;
  },
  cpuProfile: async ({ page }) => {
    await page.startCPUProfile();
    await page.evaluate(() => {
      for (let n = 0, end = performance.now() + 50; performance.now() < end; n++);
    });
    return ((await page.stopCPUProfile()) as any).profile.nodes.length > 0;
  },
  heapSnapshot: async ({ page }) => !!(await page.takeHeapSnapshot()),
  metrics: async ({ page }) => (await page.metrics()).some(metric => metric.value > 0),
  gc: async ({ page }) => {
    await page.evaluate(() => {
      (window as any).weak = new WeakRef({ gone: true });
    });
    for (let n = 0; n < 5; n++) {
      await page.requestGC();
      if (await page.evaluate(() => (window as any).weak.deref() === undefined)) return true;
      await page.waitForTimeout(50);
    }
    return false;
  },
  'throttle.cpu': async ({ page, context }) => {
    const spin = () =>
      page.evaluate(() => {
        const begun = performance.now();
        let sum = 0;
        for (let n = 0; n < 2e7; n++) sum += n % 7;
        return performance.now() - begun + (sum < 0 ? 1 : 0);
      });
    await spin();
    const before = await spin();
    await context.setCPUThrottling(8);
    const after = await spin();
    await context.setCPUThrottling(1);
    return after > before * 3;
  },
  'throttle.network': async ({ page, context }) => {
    await context.setNetworkConditions({ latency: 500 });
    const took = await page.evaluate(async () => {
      const begun = performance.now();
      await fetch('/slowed');
      return performance.now() - begun;
    });
    await context.setNetworkConditions(null);
    return took > 400;
  },
  'version.userAgent': async ({ browser }) => browser.userAgent().length > 0,
};
