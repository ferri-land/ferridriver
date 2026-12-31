import { readFileSync } from 'node:fs';

import { expect, type Page, test } from '@ferridriver/test';

import { type Facts, mainContent, missing } from '../corpus/score';

/** How the pages of `tests/assets/corpus` came to be is in its README. */
const PAGES = [
  'code', 'components', 'forum', 'guide', 'hidden', 'languages', 'news', 'nist', 'pep', 'rust-book', 'rustdoc', 'shop',
  'spa', 'sqlite', 'tables', 'weather',
];

const factsOf = (name: string): Facts => JSON.parse(readFileSync(`tests/assets/corpus/${name}.facts.json`, 'utf8'));

async function open(page: Page, name: string) {
  // Saved pages name images of the sites they are from.
  await page.route(/^https:/, route => route.abort());
  await page.goto(`/corpus/${name}.html`);
  if (name === 'spa') await page.waitForSelector('h1');
}

for (const name of PAGES) {
  test(`markdown states what the ${name} page does`, async ({ page }) => {
    await open(page, name);
    expect(missing(await page.markdown(), factsOf(name).facts)).toEqual([]);
  });

  if (factsOf(name).main) {
    test(`the main content of the ${name} page is kept and the rest left out`, async ({ page }) => {
      await open(page, name);
      expect(mainContent(await page.markdown({ main: true }), factsOf(name).main!)).toEqual({ lost: [], noise: [] });
    });
  }
}
