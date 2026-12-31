// The data tools on a phone, over the protocol its browser has.
import { expect, test } from '@ferridriver/test';

import { factsOf, open, PAGES } from '../../corpus/pages';
import { mainContent, missing } from '../../corpus/score';

test('pages read as they do on a desktop', async ({ page, baseURL }) => {
  for (const name of PAGES) {
    await open(page, name, baseURL);
    const { facts, main } = factsOf(name);
    expect(missing(await page.markdown(), facts), name).toEqual([]);
    if (main) expect(mainContent(await page.markdown({ main: true }), main), name).toEqual({ lost: [], noise: [] });
  }
});

test('typed data and sections come from a phone too', async ({ page, baseURL }) => {
  await open(page, 'shop', baseURL);
  const spec = { products: [{ selector: '.card', fields: { name: 'h3', price: { selector: '.price', type: 'number' } } }] } as const;
  const { products } = await page.extract(spec);
  expect(products.map(({ price }) => price)).toEqual([39, 25.5, 1019.99]);
  const { links, forms } = await page.extractStructured({ include: ['links', 'forms'] });
  expect(links!.some(link => link.text === 'Returns' && link.region === 'footer')).toBe(true);
  expect(forms![0].fields[0].name).toBe('q');
  expect(await page.locator('h1').markdown()).toBe('# Kettles');
});
