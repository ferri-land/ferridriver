// WebdriverIO and Cucumber suites on ferridriver: what the suite imports, answered
// here, and the hooks that bind it to each scenario.

import { defineExtension } from '@ferridriver/extension';

export default defineExtension({
  name: 'wdio',
  // A WebdriverIO suite brings its whole step library; a built-in step that
  // also matches one of its lines would be an Ambiguous failure it cannot fix.
  // And WebdriverIO runs each spec file in a worker of its own, so a page
  // object's module state starts fresh per feature file.
  config: { test: { bdd: { builtinSteps: false, isolate: 'feature' } } },
  modules: {
    'ferridriver-wdio': './core/index.ts',
    webdriverio: './modules/webdriverio.ts',
    '@wdio/globals': './modules/globals.ts',
    'expect-webdriverio': './modules/expect-webdriverio.ts',
    '@wdio/utils': './modules/wdio-utils.ts',
    '@testing-library/webdriverio': './modules/testing-library.ts',
    '@wdio/cucumber-framework': './modules/cucumber-framework.ts',
  },
  test: './test.ts',
});
