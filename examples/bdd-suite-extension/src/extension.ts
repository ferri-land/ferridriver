// What a suite gets from the package: a default for its config, and a module of
// fixtures and matchers that runs beside its tests.

import { defineExtension } from '@ferridriver/extension';

export default defineExtension({
  name: 'acme-suite',
  // Nested exactly as a config file nests it, and below everything one sets.
  config: { test: { browser: { use: { testIdAttribute: 'data-qa' } } } },
  test: './test.ts',
});
