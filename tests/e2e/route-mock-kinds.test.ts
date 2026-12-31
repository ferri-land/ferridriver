// Every kind of answer that ferrimock has, as a page gets it, on every browser.
import { test, expect } from '@ferridriver/test';
import type { Page } from '@ferridriver/test';

const ORIGIN = 'http://127.0.0.1:47831';

const EVERYTHING = `
world:
  types:
    Order: { id: integer, status: [open, paid], total: number }
  counts: { Order: 30 }
  states: { Order.status: { open: { pay: paid }, paid: {} } }
mocks:
  - { id: json, match: GET /k/json, response: { status: 201, headers: { x-made: here }, json: { a: [1, null, "ü"] } } }
  - { id: text, match: GET /k/text, response: { text: "{{ not a template }}" } }
  - { id: empty, match: DELETE /k/empty, response: { status: 204 } }
  - { id: param, match: 'GET /k/users/:id/posts/:post', response: { template: '{{ captures.id }}-{{ captures.post }}-{{ query.q }}' } }
  - { id: echo, match: PUT /k/echo, response: { template: '{{ body_json.deep.name }}|{{ headers["x-asked"] }}' } }
  - { id: cookies, match: GET /k/cookies, response: { headers: { set-cookie: "one=1; Path=/; Expires=Wed, 01 Jan 2098 00:00:00 GMT\\ntwo=2; Path=/" }, text: set } }
  - { id: down, match: GET /k/down, response: { error: network } }
  - { id: slow, match: GET /k/slow, delay: 150ms, response: { text: slow } }
  - { id: twice, priority: 200, times: 2, match: GET /k/flaky, response: { status: 503 } }
  - { id: then, match: GET /k/flaky, response: { text: up } }
  - { id: asked, match: { method: GET, url: /k/asked, query: { page: "~^[0-9]+$", debug: "!" }, headers: { x-key: secret } }, response: { text: right } }
  - { id: form, match: { method: POST, url: /k/form, form: { name: ada }, files: { doc: { type: text/* } } }, response: { status: 201 } }
  - { id: query, match: { url: /k/graphql, graphql: { query: Cart, variables: { id: 7 } } }, response: { json: { data: { cart: 7 } } } }
  - { id: other-query, priority: 1, match: POST /k/graphql, response: { status: 404 } }
  - { id: other-form, priority: 1, match: POST /k/form, response: { status: 404 } }
  - { id: pieces, match: GET /k/pieces, response: { headers: { content-type: application/x-ndjson }, stream: [ { json: { row: 1 } }, { delay: 20ms, json: { row: 2 } } ] } }
  - { id: events, match: GET /k/events, response: { sse: { events: [ { event: tick, id: "1", data: one }, { event: tick, delay: 20ms, data: two } ] } } }
  - { id: model, match: { url: /k/v1/chat/completions, ai: { protocol: openai_chat } }, response: { ai: { protocol: openai_chat, content: Hello there } } }
  - { id: tool, match: { url: /k/mcp, mcp: { tool: find } }, response: { mcp: { text: found } } }
  - { id: broken, match: GET /k/broken, chaos: { faults: [ { type: status, rate: 1.0, codes: [500] } ] }, response: { text: never } }
  - { id: patched, match: GET /fx/landed, patch: { regex: [ { pattern: landed, replacement: patched } ], headers: { add: { x-patched: "yes" } } } }
  - { id: orders, serve: Order, at: /k/orders }
  - id: socket
    match: { url: /k/socket }
    response:
      ws:
        on_connect: [ { send: welcome } ]
        on_message:
          - { match: { exact: ping }, actions: [ { send: pong } ] }
          - { match: { any: true }, actions: [ { template: "you said {{ body }}" }, { close: { code: 4000, reason: enough } } ] }
`;

interface Got {
  status: number;
  text: string;
  headers: Record<string, string>;
}

const get = (page: Page, path: string, init: RequestInit = {}) =>
  page.evaluate(
    async ([path, init]: [string, RequestInit]): Promise<Got> => {
      const response = await fetch(path, init);
      return { status: response.status, text: await response.text(), headers: Object.fromEntries(response.headers) };
    },
    [path, init] as [string, RequestInit],
  );

const json = (body: unknown): RequestInit => ({
  method: 'POST',
  headers: { 'content-type': 'application/json' },
  body: JSON.stringify(body),
});

test.describe('from a mock file', () => {
  test.beforeEach(async ({ page, context }) => {
    // A page to ask from, which is not patched.
    await page.goto('/fx/inner');
    await context.routeMock({ yaml: EVERYTHING });
  });

  test('a body, a status and headers', async ({ page, context }) => {
    const made = await get(page, '/k/json');
    expect([made.status, JSON.parse(made.text), made.headers['x-made']]).toEqual([201, { a: [1, null, 'ü'] }, 'here']);
    expect(made.headers['content-type']).toContain('application/json');
    expect((await get(page, '/k/text')).text).toBe('{{ not a template }}');
    expect((await get(page, '/k/empty', { method: 'DELETE' })).status).toBe(204);
    expect((await get(page, '/k/json', { method: 'HEAD' })).status).toBe(201);
    await get(page, '/k/cookies');
    const kept = (await context.cookies(ORIGIN)).map(({ name, value }) => `${name}=${value}`).sort();
    expect(kept).toEqual(['one=1', 'two=2']);
  });

  test('a template of what was asked', async ({ page }) => {
    expect((await get(page, '/k/users/a%20b/posts/9?q=%C3%BC')).text).toBe('a b-9-ü');
    const echoed = await get(page, '/k/echo', {
      method: 'PUT',
      headers: { 'content-type': 'application/json', 'x-asked': 'yes' },
      body: JSON.stringify({ deep: { name: 'ada' } }),
    });
    expect(echoed.text).toBe('ada|yes');
  });

  test('only what matches: query, headers and forms', async ({ page }) => {
    const key = { headers: { 'x-key': 'secret' } };
    expect((await get(page, '/k/asked?page=2', key)).text).toBe('right');
    for (const [path, init] of [['/k/asked?page=x', key], ['/k/asked?page=2&debug', key], ['/k/asked?page=2', {}]] as [string, RequestInit][])
      expect((await get(page, path, init)).status).toBe(404);
  });

  test('a form with a file', async ({ page, browserName }) => {
    test.skip(test.info().project.name === 'firefox-bidi', 'WebDriver BiDi has no body of a multipart request');
    const status = (name: string) =>
      page.evaluate(async (name: string) => {
        const body = new FormData();
        body.append('name', name);
        body.append('doc', new Blob(['hello'], { type: 'text/plain' }), 'a.txt');
        return (await fetch('/k/form', { method: 'POST', body })).status;
      }, name);
    expect([await status('ada'), await status('sam')], browserName).toEqual([201, 404]);
  });

  test('no answer, a late one, and one that comes at the third try', async ({ page }) => {
    const failed = await page.evaluate(() => fetch('/k/down').then(() => 'answered', () => 'failed'));
    expect(failed).toBe('failed');
    const took = await page.evaluate(async () => {
      const began = performance.now();
      await fetch('/k/slow');
      return performance.now() - began;
    });
    expect(took).toBeGreaterThanOrEqual(145);
    const seen = [];
    for (let attempt = 0; attempt < 3; attempt++) seen.push((await get(page, '/k/flaky')).status);
    expect(seen).toEqual([503, 503, 200]);
    expect((await get(page, '/k/broken')).status).toBe(500);
  });

  test('GraphQL, a language model and an MCP tool', async ({ page }) => {
    const cart = (id: number) => get(page, '/k/graphql', json({ query: 'query Cart($id: Int) { cart(id: $id) }', operationName: 'Cart', variables: { id } }));
    expect(JSON.parse((await cart(7)).text)).toEqual({ data: { cart: 7 } });
    expect((await cart(8)).status).toBe(404);
    const chat = { model: 'any', messages: [{ role: 'user', content: 'Hi' }] };
    const whole = JSON.parse((await get(page, '/k/v1/chat/completions', json(chat))).text);
    expect(whole.choices[0].message.content).toBe('Hello there');
    const streamed = await get(page, '/k/v1/chat/completions', json({ ...chat, stream: true }));
    const pieces = streamed.text.split('\n\n').filter((line) => line.startsWith('data: {'));
    expect(pieces.map((line) => JSON.parse(line.slice(6)).choices[0]?.delta?.content ?? '').join('')).toBe('Hello there');
    const call = { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'find', arguments: {} } };
    expect((await get(page, '/k/mcp', { ...json(call), headers: { 'content-type': 'application/json', accept: 'application/json, text/event-stream' } })).text).toContain('found');
  });

  test('pieces and events', async ({ page }) => {
    const rows = (await get(page, '/k/pieces')).text.trim().split('\n').map((line) => JSON.parse(line));
    expect(rows).toEqual([{ row: 1 }, { row: 2 }]);
    const heard = await page.evaluate(
      () =>
        new Promise((resolve) => {
          const heard: string[] = [];
          const source = new EventSource('/k/events');
          source.addEventListener('tick', (event) => {
            heard.push(`${event.lastEventId}:${event.data}`);
            if (heard.length === 2) {
              source.close();
              resolve(heard);
            }
          });
        }),
    );
    expect(heard).toEqual(['1:one', '1:two']);
  });

  test('the real answer, patched', async ({ page }) => {
    const patched = await get(page, '/fx/landed');
    expect([patched.status, patched.text, patched.headers['x-patched']]).toEqual([200, 'patched', 'yes']);
  });

  test('records that are listed, made, changed and removed', async ({ page, context }) => {
    const list = JSON.parse((await get(page, '/k/orders')).text);
    expect((Array.isArray(list) ? list : list.data).length).toBeGreaterThan(5);
    const made = await get(page, '/k/orders', json({ id: 900, status: 'open', total: 12 }));
    expect(made.status).toBe(201);
    expect(JSON.parse((await get(page, '/k/orders/900')).text)).toMatchObject({ id: 900, total: 12 });
    expect(context.world.get('Order', 900)).toMatchObject({ total: 12 });
    await get(page, '/k/orders/900', { ...json({ total: 13 }), method: 'PATCH' });
    expect(context.world.get('Order', 900)).toMatchObject({ total: 13 });
    expect((await get(page, '/k/orders/900', { method: 'DELETE' })).status).toBeLessThan(300);
    expect((await get(page, '/k/orders/900')).status).toBe(404);
  });

  test('a socket that speaks by a script', async ({ page }) => {
    const heard = await page.evaluate(
      (url: string) =>
        new Promise((resolve) => {
          const heard: string[] = [];
          const socket = new WebSocket(url);
          socket.onmessage = ({ data }) => {
            heard.push(data);
            if (data === 'welcome') socket.send('ping');
            if (data === 'pong') socket.send('hello');
          };
          socket.onclose = ({ code, reason }) => resolve([...heard, `${code} ${reason}`]);
        }),
      `${ORIGIN.replace('http', 'ws')}/k/socket`,
    );
    expect(heard).toEqual(['welcome', 'pong', 'you said hello', '4000 enough']);
  });
});

test('script files of a folder share the records of the context', async ({ page, context }) => {
  await context.routeMock({ dir: 'tests/assets/mocks', url: '**/notes/**' });
  await page.goto('/fx/landed');
  expect(JSON.parse((await get(page, '/notes/all')).text)).toEqual([]);
  await get(page, '/notes/new', json({ id: 'a', text: 'from the page' }));
  context.world.create('Note', { id: 'b', text: 'from the test' });
  const all = JSON.parse((await get(page, '/notes/all')).text);
  expect(all.map(({ text }: { text: string }) => text).sort()).toEqual(['from the page', 'from the test']);
});

test('hundreds of requests at once get their own answers', async ({ page, context }) => {
  const { http, HttpResponse } = await import('ferrimock' as any);
  http.post(`${ORIGIN}/many/:n`, async ({ params, request }: any) => HttpResponse.json([Number(params.n), await request.json()]));
  const mocks = await context.routeMock({ yaml: `mocks: [{ id: n, match: 'GET ${ORIGIN}/many/:n', response: { template: '{{ captures.n }}' } }]` });
  await page.goto('/fx/landed');
  const wrong = await page.evaluate(async () => {
    const all = Array.from({ length: 400 }, async (_, n) => {
      if (n % 2) return (await (await fetch(`/many/${n}`)).text()) === String(n);
      const [asked, sent] = await (await fetch(`/many/${n}`, { method: 'POST', body: JSON.stringify({ n }) })).json();
      return asked === n && sent.n === n;
    });
    return (await Promise.all(all)).filter((right) => !right).length;
  });
  expect(wrong).toBe(0);
  expect(mocks.stats().hits).toBe(400);
});

test('bytes arrive as they were, however many', async ({ page }) => {
  const { http, HttpResponse } = await import('ferrimock' as any);
  const size = 3_000_000;
  http.get(`${ORIGIN}/bytes`, () => HttpResponse.arrayBuffer(Uint8Array.from({ length: size }, (_, at) => (at * 31) % 256).buffer));
  await page.routeMock();
  await page.goto('/fx/landed');
  const answer = await page.evaluate(async () => {
    const bytes = new Uint8Array(await (await fetch('/bytes')).arrayBuffer());
    return [bytes.length, bytes.findIndex((byte, at) => byte !== (at * 31) % 256)];
  });
  expect(answer).toEqual([size, -1]);
});

test('a frame, a page and what they load are mocked too', async ({ page, context }) => {
  const yaml = `
mocks:
  - { id: page, match: GET https://shop.test/, response: { headers: { content-type: text/html }, text: '<title>Mocked</title><script src="/app.js"></script><iframe src="/inside"></iframe>' } }
  - { id: script, match: GET https://shop.test/app.js, response: { headers: { content-type: text/javascript }, text: 'window.ran = true' } }
  - { id: inside, match: GET https://shop.test/inside, response: { headers: { content-type: text/html }, text: '<p>inside</p>' } }
`;
  await context.routeMock({ yaml });
  await page.goto('https://shop.test/');
  await expect(page).toHaveTitle('Mocked');
  expect(await page.evaluate(() => (window as any).ran)).toBe(true);
  await expect(page.frameLocator('iframe').locator('p')).toHaveText('inside');
});

test('a redirect leads to a mock', async ({ page, context }) => {
  // Playwright's builds of these two never ask about a request that a redirect led to.
  test.skip(['firefox', 'webkit'].includes(test.info().project.name), 'the browser follows redirects by itself');
  await context.routeMock({
    yaml: `
mocks:
  - { id: login, match: POST ${ORIGIN}/login, response: { status: 303, headers: { location: /home, set-cookie: "session=1; Path=/" } } }
  - { id: home, match: GET ${ORIGIN}/home, response: { headers: { content-type: text/html }, text: '<title>Home</title>' } }
`,
  });
  let routed = 0;
  await page.route('**/home', (route) => (routed++, route.fallback()));
  await page.goto('/fx/inner');
  expect((await get(page, '/login', { method: 'POST' })).text).toBe('<title>Home</title>');
  await page.setContent('<form method="post" action="/login"><button>Log in</button></form>');
  await page.getByRole('button').click();
  await expect(page).toHaveTitle('Home');
  expect(page.url()).toBe(`${ORIGIN}/home`);
  expect((await context.cookies(ORIGIN)).map(({ name }) => name)).toContain('session');
  // A route of the page's own does not hear of it, as in Playwright.
  expect(routed).toBe(0);
});
