// Playwright's `contextOptions` are defaults: an option that any layer names wins over them, and
// those of a later layer replace those before (packages/playwright/src/index.ts, where each
// option fixture falls back to them).
import assert from 'node:assert/strict';
import { test } from '@ferridriver/test';
import { passed, run, workspace } from './support.mjs';

const CONFIG = `[test]
testMatch = ["*.spec.ts"]
features = ["*.feature"]
steps = ["steps.ts"]
[test.browser]
headless = true
[test.use]
locale = "de-DE"
[test.use.contextOptions]
locale = "it-IT"
timezoneId = "Europe/Rome"
colorScheme = "dark"
`;

const SEEN = `(page: any) => page.evaluate(() => [
  navigator.language,
  Intl.DateTimeFormat().resolvedOptions().timeZone,
  matchMedia('(prefers-color-scheme: dark)').matches,
  navigator.userAgent,
])`;

test('contextOptions fill in what no layer names', async () => {
  const cwd = await workspace({
    'ferridriver.toml': CONFIG,
    'a.spec.ts': `import { test, expect } from '@ferridriver/test';
      const seen = ${SEEN};
      test('those of the config', async ({ page, locale, timezoneId, contextOptions }) => {
        expect((await seen(page)).slice(0, 3)).toEqual(['de-DE', 'Europe/Rome', true]);
        expect([locale, timezoneId]).toEqual(['de-DE', 'Europe/Rome']);
        expect(contextOptions).toEqual({ locale: 'it-IT', timezoneId: 'Europe/Rome', colorScheme: 'dark' });
      });
      test.describe('replaced by those of a test', () => {
        test.use({ contextOptions: { locale: 'fr-FR', userAgent: 'acme' } });
        test('whole', async ({ page, locale, colorScheme, timezoneId }) => {
          const [language, zone, dark, agent] = await seen(page);
          expect([language, dark, agent]).toEqual(['de-DE', false, 'acme']);
          expect(zone).not.toBe('Europe/Rome');
          expect([locale, colorScheme, timezoneId]).toEqual(['de-DE', 'light', undefined]);
        });
        test.describe('under an option of its own', () => {
          test.use({ userAgent: 'named' });
          test('named', async ({ page }) => { expect((await seen(page))[3]).toBe('named'); });
        });
      });`,
  });
  const result = await run(['test', '--no-inherit', '--headless'], { cwd });
  passed(result);
  assert.match(result.text, /3 passed/);
});

test('a scenario has the contextOptions of the config', async () => {
  const cwd = await workspace({
    'ferridriver.toml': CONFIG,
    'steps.ts': `import { expect } from '@ferridriver/test';
      Then('it has them', async ({ page }) => {
        expect((await (${SEEN})(page)).slice(0, 3)).toEqual(['de-DE', 'Europe/Rome', true]);
      });`,
    'a.feature': 'Feature: f\n  Scenario: one\n    Then it has them\n',
  });
  passed(await run(['bdd', '--no-inherit', '--headless'], { cwd }));
});

test('an option in contextOptions that has a wrong value is named', async () => {
  const cwd = await workspace({
    'ferridriver.toml': '[test.use.contextOptions]\nisMobile = "yes"\n',
    'a.spec.ts': "import { test } from '@ferridriver/test'; test('a', () => {});",
  });
  const result = await run(['test', '--no-inherit'], { cwd });
  assert.notEqual(result.code, 0, result.text);
  assert.match(result.text, /contextOptions\.isMobile/);
});
