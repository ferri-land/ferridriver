import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from '@ferridriver/test';
import { listZipEntries, readZipEntry } from '../e2e/helpers/unzip.ts';
import { repo } from './support.mjs';
import { testServer, uiServer } from './ui-support.mjs';

function* testsOf(suite) {
  for (const entry of suite.entries) {
    if (entry.testId) yield entry;
    else yield* testsOf(entry);
  }
}

// `--workspace`: a package alone has other features, for which cargo would
// compile everything a second time.
test('Rust harness UI selects a test, serves its trace, and survives stopping the next run', async () => {
  test.setTimeout(600000);
  await uiServer(repo, ['test', '--ui', '--ui-port', '0', '--headless', '--no-inherit', '--config', 'examples/rust-e2e/ferridriver.toml', 'examples/rust-e2e/tests/e2e.rs', '--', '--workspace', '--locked'], async url => {
    await testServer(url, async ui => {
      const listed = await ui.call('listTests');
      assert.equal(listed.status, 'passed', JSON.stringify(listed.report.filter(event => event.method === 'onError')));
      const projects = listed.report.filter(event => event.method === 'onProject');
      const tests = projects.flatMap(event => event.params.project.suites).flatMap(suite => [...testsOf(suite)]);
      const chosen = tests.find(test => test.title === 'lists_seeded_users');
      assert.ok(chosen);
      assert.equal(chosen.location.file, 'examples/rust-e2e/tests/e2e.rs');

      assert.equal((await ui.call('runTests', { testIds: [chosen.testId], trace: 'on' })).status, 'passed');
      assert.deepEqual(ui.reports('onTestBegin').map(event => event.params.testId), [chosen.testId]);
      assert.equal(ui.reports('onEnd').length, 1, 'one run, however many binaries take part in it');
      const attached = ui.reports('onAttach').flatMap(event => event.params.attachments);
      const trace = attached.find(attachment => attachment.name === 'trace');
      assert.ok(trace);
      const bytes = new Uint8Array(await readFile(trace.path));
      const entry = listZipEntries(bytes).find(entry => entry.name === 'trace.trace');
      assert.ok(entry);
      const lines = new TextDecoder().decode(readZipEntry(bytes, entry)).trimEnd().split('\n').map(JSON.parse);
      assert.equal(lines[0].type, 'context-options');
      assert.equal(lines[0].version, 8);
      const goto = lines.find(line => line.type === 'before' && line.method === 'goto');
      assert.ok(goto.stack[0].file.startsWith('/') || goto.stack[0].file.includes(':'), 'the file as it is on disk');

      ui.events.length = 0;
      const running = await ui.send('runTests', { trace: 'on', repeatEach: 40 });
      await ui.waitReport('onTestBegin');
      await ui.call('stopTests');
      for (;;) {
        const message = await ui.next();
        if (message.id !== running) continue;
        assert.equal(message.result.status, 'failed');
        break;
      }
      assert.ok(ui.reports('onTestEnd').length < tests.length * 40);
      assert.equal((await ui.call('runTests', { testIds: [chosen.testId], trace: 'on' })).status, 'passed');
    });
  }, 600000);
});
