import { expect, test } from '@ferridriver/test';

import { setBody } from './helpers/html';

const SHOP = `<h1> Kettles </h1>
  <div class="card" data-id="7"><h3>Steel <em>kettle</em></h3><a href="/p/1">Details</a><span class="price">$1,039.50 per box</span><span class="tag">hot</span><span class="tag">new</span><p class="off" style="display:none">SECRET</p></div>
  <div class="card" data-id="8"><h3>Glass kettle</h3><a href="/p/2">Details</a><span class="price">25,50 €</span></div>
  <x-maker></x-maker><script>customElements.define('x-maker', class extends HTMLElement { constructor() { super(); this.attachShadow({ mode: 'open' }).innerHTML = '<b class="maker">Acme</b>'; } })</script>`;

test('extract answers with a value for each field', async ({ page }) => {
  await page.goto('/empty.html');
  await setBody(page, SHOP);
  const origin = new URL(page.url()).origin;
  const data = await page.extract({
    title: 'h1',
    maker: '.maker',
    count: { selector: '.card', type: 'count' },
    sold: { selector: '.sold', type: 'boolean' },
    products: [
      {
        selector: '.card',
        fields: {
          id: { attribute: 'data-id', type: 'integer' },
          name: 'h3',
          heading: { selector: 'h3', type: 'markdown' },
          url: 'a@href',
          price: { selector: '.price', type: 'number' },
          unit: { selector: '.price', regex: 'per (.+)', default: 'each' },
          tags: ['.tag'],
          hidden: '.off',
        },
      },
    ],
  });
  expect(data).toEqual({
    title: 'Kettles',
    maker: 'Acme',
    count: 2,
    sold: false,
    products: [
      { id: 7, name: 'Steel kettle', heading: '### Steel *kettle*', url: `${origin}/p/1`, price: 1039.5, unit: 'box', tags: ['hot', 'new'], hidden: '' },
      { id: 8, name: 'Glass kettle', heading: '### Glass kettle', url: `${origin}/p/2`, price: 25.5, unit: 'each', tags: [], hidden: null },
    ],
  });
});

test('extract takes any selector a locator does, from a page and from an element', async ({ page }) => {
  await setBody(page, SHOP);
  expect(await page.extract({ link: 'role=link >> nth=1', glass: 'text=Glass' })).toEqual({ link: 'Details', glass: 'Glass kettle' });
  expect(await page.locator('.card').nth(1).extract({ name: 'h3', id: '@data-id' })).toEqual({ name: 'Glass kettle', id: '8' });
  expect(await page.mainFrame().extract('h1')).toBe('Kettles');
});

test('extract says what is wrong and where', async ({ page }) => {
  await setBody(page, SHOP);
  await expect(page.extract({ a: { selector: 'h1', type: 'colour' as any } })).rejects.toThrow('$.a.type: no such type: colour');
  await expect(page.extract({ a: { selector: '.gone', required: true } })).rejects.toThrow("$.a: required, and nothing usable matches '.gone'");
  await expect(page.extract({ a: 'h1 >>> [' })).rejects.toThrow(/selector/i);
});

test('extract by JSON Schema takes selectors and what the page says about itself', async ({ page }) => {
  await page.setContent(`<html><head><meta name="author" content="Newsroom"><script type="application/ld+json">
    {"@type":"Product","name":"Steel kettle","brand":{"@type":"Brand","name":"Acme"},"offers":{"price":"39.00"}}</script></head>
    <body><span class="stock">12 left</span><table><tr><th>Weight</th><td>1.2 kg</td></tr><tr><th>Color</th><td>Blue</td></tr></table></body></html>`);
  const schema = {
    type: 'object',
    required: ['name', 'price', 'stock'],
    properties: {
      name: { type: 'string' },
      price: { type: 'number' },
      brand: { type: 'string' },
      author: { type: 'string' },
      weight: { type: 'string' },
      stock: { type: 'integer', selector: '.stock' },
      rating: { type: 'number' },
    },
  };
  expect(await page.extract(schema)).toEqual({
    name: 'Steel kettle', price: 39, brand: 'Acme', author: 'Newsroom', weight: '1.2 kg', stock: 12,
  });
  await expect(page.extract({ ...schema, required: ['rating'] })).rejects.toThrow("missing required property 'rating'");
});

test('extract follows the pages of a list by link', async ({ page }) => {
  await page.route(/\/list\//, route => {
    const at = Number(new URL(route.request().url()).pathname.split('/').pop());
    const next = at < 4 ? `<a rel="next" href="${at + 1}">Next</a>` : '';
    return route.fulfill({ contentType: 'text/html', body: `<h1>Page ${at}</h1><ul><li>${at}a</li><li>${at}b</li></ul>${next}` });
  });
  await page.goto('/list/1');
  const spec = { title: 'h1', items: ['li'] };
  expect(await page.extract(spec, { next: 'a[rel=next]' })).toEqual({ title: 'Page 1', items: ['1a', '1b', '2a', '2b', '3a', '3b', '4a', '4b'] });
  await page.goto('/list/1');
  expect((await page.extract(spec, { next: 'a[rel=next]', pages: 2 })).items).toEqual(['1a', '1b', '2a', '2b']);
});

test('extract follows the pages of a list by button', async ({ page }) => {
  await setBody(page, `<ul></ul><button>Next</button><script>
    let at = 0; const show = () => { at++; document.querySelector('ul').innerHTML = '<li>' + at + '</li>'; document.querySelector('button').disabled = at === 3; };
    document.querySelector('button').onclick = () => setTimeout(show, 30); show();</script>`);
  expect(await page.extract(['li'], { next: 'button' })).toEqual(['1', '2', '3']);
});

test('extractStructured answers with the sections asked for', async ({ page }) => {
  await page.goto('/corpus/shop.html');
  const origin = new URL(page.url()).origin;
  const shop = await page.extractStructured({ include: ['metadata', 'links', 'images', 'forms', 'text'] });
  expect(shop.title).toBe('Kettles - Acme Store');
  expect(shop.canonicalUrl).toBe('https://shop.example.com/kettles');
  expect(shop.openGraph).toEqual({ 'og:title': 'Kettles', 'og:type': 'website' });
  expect(shop.jsonLd![0]['@type']).toBe('ItemList');
  expect(shop.links!.find(link => link.url === `${origin}/p/1`)!.text).toContain('Steel kettle 1.7 l');
  expect(shop.links!.find(link => link.text === 'Returns')!.region).toBe('footer');
  expect(shop.links!.some(link => link.text === 'Hidden menu entry')).toBe(false);
  expect(shop.images![0]).toEqual({ url: `${origin}/img/k1.jpg`, alt: 'Steel kettle' });
  expect(shop.forms![0]).toMatchObject({ action: `${origin}/search`, method: 'get', fields: [{ name: 'q', type: 'search', placeholder: 'Search products' }, { type: 'submit', label: 'Search' }] });
  expect(shop.text).toContain('Boils in three minutes.');
  expect(shop.markdown).toBeUndefined();

  const news = await page.goto('/corpus/news.html').then(() => page.extractStructured({ main: true }));
  expect(news.author).toBe('Newsroom');
  expect(news.published).toBe('2026-05-04T08:00:00Z');
  expect(news.feeds).toEqual([{ url: `${origin}/feed.xml`, type: 'application/rss+xml', title: 'Top stories' }]);
  expect(news.markdown).not.toContain('Most read');
});

test('extractStructured reads tables with their spans, and one element', async ({ page }) => {
  await page.goto('/corpus/tables.html');
  const { tables } = await page.extractStructured({ include: ['tables'] });
  expect(tables![0]).toEqual({ caption: 'Results', headers: ['Team', 'Score', ''], rows: [['Red', '1', '2'], ['Red', '3', '4'], ['Total', '4', '6']], truncated: false });
  expect(tables!.length).toBe(5);
  const one = await page.extractStructured({ selector: '#plain', include: ['tables', 'markdown'], maxTableRows: 1 });
  expect(one.tables).toEqual([{ headers: [], rows: [['a1', 'b1']], truncated: true }]);
  expect(one.markdown).toBe('|  |  |\n| --- | --- |\n| a1 | b1 |\n| a2 | b2 |');
  await expect(page.extractStructured({ selector: '#gone', timeout: 200 })).rejects.toThrow(/Timeout 200ms/);
});

test('extractStructured checks its answer against a schema', async ({ page }) => {
  await setBody(page, '<h1>Title</h1>');
  const good = await page.extractStructured({ include: ['markdown'], schema: { required: ['markdown'] } });
  expect(good.schemaValid).toBe(true);
  const bad = await page.extractStructured({ include: ['markdown'], schema: { required: ['tables'] } });
  expect(bad.schemaValid).toBe(false);
  expect(bad.schemaErrors!.join()).toContain('tables');
});
