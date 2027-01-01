// What a browser is said to be able to do, held against what it does. Each feature is asked for in
// the browser: one it has must show its effect, and one it lacks must be refused in the same words
// that `browser.support()` has for it, and not be passed over in silence.

import { test, describe, expect } from '@ferridriver/test';
import type { BrowserContext, BrowserFeature, BrowserType, Page } from '@ferridriver/test';
import { bloodBrowser, chromium, firefox, ladybird, lightpanda, safari, webkit } from '@ferridriver/test';
import { probes, serve } from './helpers/features';
import { fxWsUrl } from './helpers/server';

const types: Record<string, () => BrowserType> = {
  chromium,
  firefox,
  webkit,
  safari,
  ladybird,
  lightpanda,
  'blood-browser': bloodBrowser,
};

/** What a probe cannot do without, and is refused where the browser lacks it. */
const needs: Record<string, BrowserFeature> = {
  'workers.evaluate': 'workers',
  'downloads.cancel': 'downloads',
  'pdf.pages': 'pdf',
};

const refusalOf = (work: Promise<unknown>) =>
  work.then(
    () => null,
    (error: unknown) => error,
  );

describe('a feature that is asked for', () => {
  let served: Awaited<ReturnType<typeof serve>>;
  test.beforeAll(async () => {
    served = await serve();
  });
  test.afterAll(() => {
    served.server.close();
  });

  for (const [name, probe] of Object.entries(probes)) {
    // Chrome records one trace at a time for the whole process, which workers may share.
    const details = name === 'tracing' ? { lock: 'chrome-trace' } : {};
    test(name, details, async ({ browser, browserName, context, page, baseURL }) => {
      test.skip(name === 'crashes' && browserName === 'webkit', 'no address makes it crash');
      const asksFirst = needs[name];
      const feature = asksFirst && !browser.supports(asksFirst) ? asksFirst : (name as BrowserFeature);
      const support = browser.support(feature);
      expect(browser.supports(feature)).toBe(support.state !== 'no');

      const made: BrowserContext[] = [];
      const fresh = async (options?: Record<string, unknown>): Promise<Page> => {
        const own = await browser.newContext(options);
        made.push(own);
        return own.newPage();
      };
      await page.goto(`${served.base}/`);
      const asked = probe({ browser, browserName, context, page, base: served.base, asked: served.asked, echo: fxWsUrl(baseURL), fresh });
      try {
        if (support.state === 'no') {
          const { state: _, ...reasons } = support;
          expect(await refusalOf(asked)).toMatchObject({ feature, ...reasons });
        } else {
          expect(await asked).toBe(true);
        }
      } finally {
        await Promise.all(made.map(own => own.close()));
      }
    });
  }
});

describe('a launch option', () => {
  const options: [BrowserFeature, Record<string, unknown>][] = [
    ['launch.headless', { headless: true }],
    ['launch.headed', { headless: false }],
    ['launch.args', { args: ['--acme'] }],
    ['launch.ignoreDefaultArgs', { ignoreDefaultArgs: ['--acme'] }],
    ['launch.proxy', { proxy: { server: 'http://127.0.0.1:9' } }],
    ['launch.extensions', { extensions: ['/acme'] }],
  ];

  for (const [feature, option] of options) {
    test(`${feature} is refused before a process starts where the browser lacks it`, async ({ browser }) => {
      const type = types[browser.browserType().name()]();
      const support = type.support(feature);
      test.skip(support.state !== 'no', 'the browser has it');
      const { state: _, ...reasons } = support as { state: 'no'; why: string };
      const launched = type.launch({ headless: type.supports('launch.headless'), ...option });
      expect(await refusalOf(launched)).toMatchObject({ feature, ...reasons });
    });
  }
});

test('a name that is no feature is an error that names the closest one', ({ browser }) => {
  expect(() => browser.supports('timezon' as BrowserFeature)).toThrow(/unknown feature "timezon"; did you mean "timezone"\?/);
  expect(() => browser.browserType().support('timezon' as BrowserFeature)).toThrow(/did you mean "timezone"/);
});

test('a refusal names the browser, the feature and the reason in one sentence', async ({ browser, page }) => {
  test.skip(browser.supports('coverage'), 'the browser has it');
  const error = (await refusalOf(page.coverage.startJSCoverage())) as Error & { browser: string; why: string; instead: string };
  expect(error.message).toContain(`${error.browser} has no coverage: ${error.why}. Instead: ${error.instead}`);
});

test('a maximized viewport is refused where there is no window', async ({ browser }) => {
  test.skip(browser.supports('window'), 'the browser has one');
  expect(await refusalOf(browser.newContext({ viewport: 'maximized' }))).toMatchObject({ feature: 'window' });
});
