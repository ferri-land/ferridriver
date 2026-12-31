import { expect, test } from '@ferridriver/test';

import { factsOf, open, PAGES } from '../corpus/pages';
import { mainContent, missing } from '../corpus/score';

// Saved pages name images of the sites they are from.
test.beforeEach(async ({ page }) => {
  await page.route(/^https:/, route => route.abort());
});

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
