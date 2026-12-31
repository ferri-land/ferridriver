// Playwright resolves a glob against `baseURL` as it does the URL of a `goto`.
import { test, expect } from '@ferridriver/test';

const get = (url: string) => fetch(url).then((response) => response.text());

test('route and unroute', async ({ page, context }) => {
  await context.route('/glob/context', (route) => route.fulfill({ body: 'context' }));
  await page.route('/glob/*', (route) => (route.request().url().endsWith('/page') ? route.fulfill({ body: 'page' }) : route.fallback()));
  await page.goto('/fx/landed');
  expect(await page.evaluate(get, '/glob/page')).toBe('page');
  expect(await page.evaluate(get, '/glob/context')).toBe('context');
  await page.unroute('/glob/*');
  expect(await page.evaluate(get, '/glob/page')).not.toBe('page');
});

test('waitForURL, waitForRequest, waitForResponse and frame', async ({ page, baseURL }) => {
  const [request, response] = await Promise.all([
    page.waitForRequest('/fx/landed'),
    page.waitForResponse('/fx/*'),
    page.goto('/fx/landed'),
  ]);
  expect([request.url(), response.url()]).toEqual([`${baseURL}/fx/landed`, `${baseURL}/fx/landed`]);
  await page.waitForURL('/fx/landed');
  expect(page.frame({ url: '/fx/landed' })).not.toBeNull();
  expect(page.frame({ url: '/fx/other' })).toBeNull();
});

test('routeWebSocket takes a base of http for one of ws', async ({ page, baseURL }) => {
  await page.routeWebSocket('/glob/socket', (socket) => void socket.onMessage((message) => socket.send(`mocked ${message}`)));
  await page.goto('/fx/landed');
  const url = `${baseURL!.replace('http', 'ws')}/glob/socket`;
  const heard = await page.evaluate(
    (url: string) =>
      new Promise((resolve) => {
        const socket = new WebSocket(url);
        socket.onopen = () => socket.send('hi');
        socket.onmessage = (event) => resolve(event.data);
      }),
    url,
  );
  expect(heard).toBe('mocked hi');
});

test('what a handler sends right after connectToServer arrives, and a close without a reason has none', async ({ page, baseURL }) => {
  const url = `${baseURL!.replace('http', 'ws')}/fx/ws`;
  await page.routeWebSocket('/fx/ws', (socket) => {
    const server = socket.connectToServer();
    server.onMessage((message) => {
      socket.send(`echo ${message}`);
      void socket.close();
    });
    void server.send('early');
  });
  await page.goto('/fx/landed');
  const heard = await page.evaluate(
    (url: string) =>
      new Promise((resolve) => {
        const heard: string[] = [];
        const socket = new WebSocket(url);
        socket.onmessage = (event) => heard.push(event.data);
        socket.onclose = (event) => resolve([...heard, event.reason]);
      }),
    url,
  );
  expect(heard).toEqual([expect.stringContaining('early'), '']);
});
