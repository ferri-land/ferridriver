// `msw` and `@msw/playwright` as `[test] nativeMsw = true` serves them: the API
// of the packages, run by ferrimock in the realm of the tests.
import { test as base, expect } from '@ferridriver/test';
import type { Page } from '@ferridriver/test';
import { fxWsUrl } from './helpers/server';

const { http, HttpResponse, passthrough, ws } = (await import('msw' as any)) as any;
const { defineNetworkFixture } = (await import('@msw/playwright' as any)) as any;

interface Network {
  readonly readyState: 0 | 1;
  enable(): Promise<void>;
  disable(): Promise<void>;
  configure(options: object): void;
  use(...handlers: unknown[]): void;
  resetHandlers(...handlers: unknown[]): void;
  restoreHandlers(): void;
  listHandlers(): unknown[];
}

const test = base.extend<{ network: Network }>({
  network: [
    async ({ context }, use) => {
      const network: Network = defineNetworkFixture({
        context,
        handlers: [http.get('/msw/user', () => HttpResponse.json({ name: 'initial' }))],
      });
      await network.enable();
      await use(network);
      if (network.readyState === 1) await network.disable();
      // What a test defined and did not use would be there for the routeMock() of the next.
      await context.clearMocks();
    },
    { auto: true },
  ],
});

const text = (page: Page, url: string, init?: RequestInit) =>
  page.evaluate(async ([url, init]: [string, RequestInit | undefined]) => (await fetch(url, init)).text(), [url, init] as [string, RequestInit | undefined]);

const open = (page: Page) => page.goto('/fx/landed');

test('a merely defined handler does not answer, one that is used does', async ({ page, network }) => {
  http.get('/msw/user', () => HttpResponse.json({ name: 'only defined' }));
  await open(page);
  expect(JSON.parse(await text(page, '/msw/user'))).toEqual({ name: 'initial' });
  network.use(http.get('/msw/user', () => HttpResponse.json({ name: 'used' })));
  expect(JSON.parse(await text(page, '/msw/user'))).toEqual({ name: 'used' });
});

test('the newest use() comes first, and resetHandlers brings the initial ones back', async ({ page, network }) => {
  const answer = (name: string, options?: object) => http.get('/msw/user', () => HttpResponse.text(name), options);
  await open(page);
  network.use(answer('first'));
  network.use(answer('once', { once: true }), answer('second'));
  expect(network.listHandlers()).toHaveLength(4);
  expect(await text(page, '/msw/user')).toBe('once');
  expect(await text(page, '/msw/user')).toBe('second');
  network.restoreHandlers();
  expect(await text(page, '/msw/user')).toBe('once');
  network.resetHandlers();
  expect(JSON.parse(await text(page, '/msw/user'))).toEqual({ name: 'initial' });
  network.resetHandlers(answer('replaced'));
  network.resetHandlers();
  expect(await text(page, '/msw/user')).toBe('replaced');
  expect(() => network.use([answer('an array')])).toThrow('Did you forget to spread');
});

test('a resolver sees the request, and may leave it to the next or to the server', async ({ page, network, baseURL }) => {
  const seen: string[] = [];
  network.use(
    http.post('/msw/echo', async ({ request }: any) => {
      seen.push(request.url);
      if (request.headers.get('x-next')) return undefined;
      return HttpResponse.text(await request.text());
    }),
    http.post('/msw/echo', () => HttpResponse.text('the next one')),
    http.get('/fx/landed', () => passthrough()),
  );
  await open(page);
  expect(await text(page, '/msw/echo?a=1&a=2', { method: 'POST', body: 'hello' })).toBe('hello');
  expect(await text(page, '/msw/echo', { method: 'POST', headers: { 'x-next': '1' } })).toBe('the next one');
  expect(seen).toEqual([`${baseURL}/msw/echo?a=1&a=2`, `${baseURL}/msw/echo`]);
  expect(await text(page, '/fx/landed')).toBe('landed');
});

test('a relative URL is the page\'s: no other host, and not its document', async ({ page, network, baseURL }) => {
  network.use(
    http.get('/fx/landed', () => HttpResponse.text('mocked')),
    http.get(/other\.test\/msw/, () => HttpResponse.text('by expression', { headers: { 'access-control-allow-origin': '*' } })),
  );
  const document = await open(page);
  expect(await document!.text()).not.toBe('mocked');
  expect(await text(page, '/fx/landed')).toBe('mocked');
  expect(await text(page, 'http://other.test/msw/1')).toBe('by expression');
  expect(await text(page, `${baseURL}/fx/landed`)).toBe('mocked');
});

test('disable leaves the page alone until enable', async ({ page, network }) => {
  network.use(http.get('/fx/landed', () => HttpResponse.text('mocked')));
  await open(page);
  await network.disable();
  expect(await text(page, '/fx/landed')).not.toBe('mocked');
  await expect(network.disable()).rejects.toThrow('already disabled');
  await network.enable();
  expect(await text(page, '/fx/landed')).toBe('mocked');
  await expect(network.enable()).rejects.toThrow('already enabled');
});

test('onUnhandledFrame hears of what no handler answers, and can fail it', async ({ page, context, network }) => {
  await network.disable();
  const seen: string[] = [];
  const watched = defineNetworkFixture({
    context,
    handlers: [http.get('/msw/user', () => HttpResponse.text('known'))],
    onUnhandledFrame: ({ frame }: any) => void seen.push(`${frame.protocol} ${frame.data.request.method} ${new URL(frame.data.request.url).pathname}`),
  });
  await watched.enable();
  await open(page);
  await text(page, '/msw/user');
  await text(page, '/msw/unknown', { method: 'PUT', body: 'x' }).catch(() => {});
  expect(seen).toEqual(['http GET /fx/landed', 'http PUT /msw/unknown']);
  await watched.disable();

  watched.configure({ onUnhandledFrame: 'error' });
  await watched.enable();
  expect(await page.evaluate(() => fetch('/msw/unknown').then(() => 'answered', () => 'failed'))).toBe('failed');
  await watched.disable();
});

const talk = (page: Page, url: string, say?: string) =>
  page.evaluate(
    ([url, say]: [string, string | undefined]) =>
      new Promise<string[]>((resolve) => {
        const heard: string[] = [];
        const socket = new WebSocket(url);
        if (say) socket.onopen = () => socket.send(say);
        socket.onmessage = (event) => heard.push(String(event.data));
        socket.onclose = (event) => resolve([...heard, `${event.code}:${event.reason}`]);
      }),
    [url, say] as [string, string | undefined],
  );

test('every listener of a socket hears of it, whichever use() it came with', async ({ page, network }) => {
  const chat = ws.link('ws://chat.test/room');
  network.use(chat.addEventListener('connection', ({ client }: any) => client.send('one')));
  network.use(
    ws.link('ws://chat.test/*').addEventListener('connection', ({ client }: any) => {
      client.addEventListener('message', (event: any) => {
        client.send(`heard ${event.data}`);
        client.close(4001, 'done');
      });
    }),
  );
  await open(page);
  const heard = await talk(page, 'ws://chat.test/room', 'hi');
  expect(heard).toEqual(['one', 'heard hi', '4001:done']);
});

test('a socket can go on to the real server through its mock', async ({ page, network, baseURL }) => {
  const url = fxWsUrl(baseURL);
  network.use(
    ws.link(url).addEventListener('connection', ({ server, client }: any) => {
      server.connect();
      server.send('from the mock');
      server.addEventListener('message', (event: any) => {
        event.preventDefault();
        client.send(`mocked ${event.data}`);
        client.close();
      });
    }),
  );
  await open(page);
  const heard = await talk(page, url);
  expect(heard).toEqual([expect.stringMatching(/^mocked .*from the mock/), '1000:']);
});

test('routeMock with handlers mounts those alone', async ({ page, network }) => {
  await network.disable();
  http.get('/msw/b', () => HttpResponse.text('defined'));
  await page.routeMock([http.get('/msw/a', () => HttpResponse.text('given'))], { notFound: { status: 404 }, url: '/msw/*' });
  await open(page);
  expect(await text(page, '/msw/a')).toBe('given');
  expect(await page.evaluate(() => fetch('/msw/b').then((response) => response.status))).toBe(404);
});
