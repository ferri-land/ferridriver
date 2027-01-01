// Checked by the compiler alone: the features that a test may say it needs.

import { test } from '@ferridriver/test';

test('one', { needs: 'pdf' }, async () => {});
test('more', { needs: ['pdf', 'network.webSockets'], tag: '@smoke' }, async () => {});
test.describe('a block', { needs: 'coverage' }, () => {});
test.describe.configure({ needs: ['viewport.mobile'] });
// @ts-expect-error no such feature
test('misspelt', { needs: 'pfd' }, async () => {});
// @ts-expect-error no such feature
test.describe.configure({ needs: ['pfd'] });
