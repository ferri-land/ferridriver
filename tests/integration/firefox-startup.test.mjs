import assert from 'node:assert/strict';
import { chmod, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { test } from '@ferridriver/test';
import { workspace } from './support.mjs';

test.skip(process.platform === 'win32', 'stands a shell script in for Firefox');

// Firefoxes of one name take turns at starting, whatever their profiles.
for (const [name, options] of [['juggler', {}], ['bidi', { channel: 'moz-firefox' }]]) {
  test(`${name}: no two launches start Firefox under one name`, async () => {
    const root = await workspace({
      firefox: '#!/bin/sh\necho "$MOZ_APP_REMOTINGNAME" >> "${0%/*}/names"\nexit 1\n',
    });
    const executablePath = join(root, 'firefox');
    await chmod(executablePath, 0o755);
    const launches = Array.from({ length: 3 }, () => firefox().launch({ headless: true, executablePath, ...options }));
    const outcomes = await Promise.allSettled(launches);
    assert.deepEqual(outcomes.map(outcome => outcome.status), ['rejected', 'rejected', 'rejected']);
    const started = (await readFile(join(root, 'names'), 'utf8')).split('\n').slice(0, -1);
    assert.equal(started.length, 3, String(outcomes[0].reason));
    assert.ok(started.every(Boolean), 'Firefox started under its own name');
    assert.equal(new Set(started).size, 3, started.join(' '));
  });
}
