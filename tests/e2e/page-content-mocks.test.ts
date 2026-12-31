// What a mock answers is read like what a site does: `routeMock` in every browser, and
// MSW's own API as `[test] nativeMsw = true` serves it.
import { expect, test } from '@ferridriver/test';

const { http, HttpResponse } = (await import('msw' as any)) as any;
const { defineNetworkFixture } = (await import('@msw/playwright' as any)) as any;

// A shop that shows what its API answers, a page at a time.
const SHOP = `<h1>Orders</h1><ul></ul><button>Next</button><script>
  let at = 0;
  const next = async () => {
    const { orders, more } = await (await fetch('/api/orders?page=' + ++at)).json();
    document.querySelector('ul').innerHTML = orders.map(name => '<li>' + name + '<span style="display:none">SECRET</span></li>').join('');
    document.querySelector('button').disabled = !more;
  };
  document.querySelector('button').onclick = next; next();</script>`;

test('a page whose data MSW answers is read, followed and extracted', async ({ page, context }) => {
  const network = defineNetworkFixture({
    context,
    handlers: [
      http.get('/api/orders', ({ request }: any) => {
        const at = Number(new URL(request.url).searchParams.get('page'));
        return HttpResponse.json({ orders: [`${at}a`, `${at}b`], more: at < 3 });
      }),
    ],
  });
  await network.enable();
  try {
    await page.route('**/orders', route => route.fulfill({ contentType: 'text/html', body: SHOP }));
    await page.goto('/orders');
    await expect(page.locator('li')).toHaveCount(2);
    expect(await page.markdown()).toBe('# Orders\n\n- 1a\n- 1b\n\nNext');
    expect(await page.extract({ items: ['li'] }, { next: 'button' })).toEqual({ items: ['1a', '1b', '2a', '2b', '3a', '3b'] });
  } finally {
    await network.disable();
    await context.clearMocks();
  }
});

test('data a page asks for is mocked and then read', async ({ page, context }) => {
  await context.route('**/api/orders', route => route.fulfill({ json: [{ id: 7, total: '12.50' }] }));
  await page.goto('/empty.html');
  await page.evaluate(async () => {
    const orders = await (await fetch('/api/orders')).json();
    document.body.innerHTML = `<table><tr><th>Order</th><th>Total</th></tr>${orders.map((o: any) => `<tr><td>${o.id}</td><td>${o.total}</td></tr>`).join('')}</table>`;
  });
  const { tables } = await page.extractStructured({ include: ['tables'] });
  expect(tables![0].rows).toEqual([['7', '12.50']]);
});

test('headers, cookies and storage of a context are those pages are read with', async ({ browser, baseURL }) => {
  const cookie = { name: 'user', value: 'acme', domain: '127.0.0.1', path: '/', expires: -1, httpOnly: false, secure: false, sameSite: 'Lax' as const };
  const context = await browser.newContext({
    baseURL,
    extraHTTPHeaders: { 'x-probe': 'yes' },
    storageState: { cookies: [cookie], origins: [{ origin: baseURL!, localStorage: [{ name: 'theme', value: 'dark' }] }] },
  });
  try {
    const page = await context.newPage();
    await page.route('**/whoami', async route => {
      const headers = await route.request().allHeaders();
      await route.fulfill({ contentType: 'text/html', body: `<p>${headers['x-probe']}</p><p id="c"></p><p id="t"></p><script>c.textContent = document.cookie; t.textContent = localStorage.theme</script>` });
    });
    await page.goto('/whoami');
    expect(await page.extract(['p'])).toEqual(['yes', 'user=acme', 'dark']);
  } finally {
    await context.close();
  }
});
