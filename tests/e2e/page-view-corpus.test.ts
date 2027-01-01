// Every fact listed beside a page of `tests/assets/views` is in the page's view, in every
// browser, however the view is asked for.
import { readdirSync, readFileSync } from 'node:fs';

import { expect, test } from '@ferridriver/test';

import { follow, view } from './helpers/view';

interface Facts {
  shows: string[];
  hides: string[];
  once: string[];
  refs: string[];
}

const DIR = 'tests/assets/views';
const PAGES = readdirSync(DIR).filter(file => file.endsWith('.facts.json')).map(file => file.slice(0, -'.facts.json'.length));
const factsOf = (name: string): Facts => JSON.parse(readFileSync(`${DIR}/${name}.facts.json`, 'utf8'));

/** What `docs/backend-quirks.md` says these cannot show. */
const LIMITS: Record<string, Record<string, string[]>> = {
  lightpanda: {
    order: ['missing: Was ~~50.00 EUR~~ until Friday'],
    pictures: ['missing: [no text, 90x90]', 'missing: New: Mug'],
  },
};

/** The view without the address and the title above it. */
const tree = (view: string) => view.slice(view.indexOf('### Snapshot'));

function wrong(view: string, facts: Facts, limits: string[]) {
  const times = (fact: string) => view.split(fact).length - 1;
  return [
    ...facts.shows.filter(fact => !times(fact)).map(fact => `missing: ${fact}`),
    ...facts.hides.filter(times).map(fact => `shown: ${fact}`),
    ...facts.once.filter(fact => times(fact) > 1).map(fact => `repeated: ${fact}`),
    ...facts.refs.filter(fact => !times(`${fact} [ref=`)).map(fact => `no ref: ${fact}`),
  ].filter(each => !limits.includes(each));
}

for (const name of PAGES) {
  const facts = factsOf(name);

  test(`the view of the ${name} page has all a person sees there`, async ({ page, browserName }) => {
    const limits = LIMITS[browserName]?.[name] ?? [];
    await page.goto(`/views/${name}.html`);
    const whole = tree((await page.snapshotForAI()).full);
    expect(wrong(whole, facts, limits)).toEqual([]);
    for (const [, ref] of whole.matchAll(/\[ref=([^\]]+)\]/g))
      expect(await page.getByRef(ref).count(), ref).toBe(1);

    const body = tree((await page.snapshotForAI({ selector: 'body' })).full);
    expect(body.split('\n').slice(1)).toEqual(whole.split('\n').slice(1));
  });

  test(`a cut view of the ${name} page leads to the rest of it`, async ({ page }) => {
    await page.goto(`/views/${name}.html`);
    const whole = view(await page.snapshotForAI());
    const cut = view(await page.snapshotForAI({ maxChars: 400 }));
    expect(await follow(page, whole, cut, 400)).toBe(whole);
  });
}
