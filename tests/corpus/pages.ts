import { readFileSync } from 'node:fs';

import { type Page } from '@ferridriver/test';

import { type Facts } from './score';

/** The pages of `tests/assets/corpus` that have facts. */
export const PAGES = [
  'code', 'components', 'forum', 'guide', 'hidden', 'languages', 'news', 'nist', 'pep', 'rust-book', 'rustdoc', 'shop',
  'spa', 'sqlite', 'tables', 'weather',
];

export const factsOf = (name: string): Facts => JSON.parse(readFileSync(`tests/assets/corpus/${name}.facts.json`, 'utf8'));

export async function open(page: Page, name: string, base = '') {
  await page.goto(`${base}/corpus/${name}.html`);
  if (name === 'spa') await page.waitForSelector('h1');
}
