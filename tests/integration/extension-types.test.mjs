// What `@ferridriver/extension` says of a reporter's events, held against those of a run: each is
// compiled as a literal, where a property that no type has, or that is missing, is an error.
import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { test } from '@ferridriver/test';
import { quote, repo, run, workspace } from './support.mjs';

test('the events of a run are what their types say', async () => {
  test.setTimeout(60000);
  const cwd = await workspace({
    'ferridriver.toml': `[extensions.acme]
path = "./acme.ts"
allow = { write = ["."] }
[test]
testMatch = ["*.spec.ts"]
workers = 1
retries = 1
reporter = ["acme_log"]
`,
    'acme.ts': `import { appendFileSync } from 'node:fs';
export default { name: 'acme', permissions: { write: ['.'] }, reporters: {
  log: { run: ({ event }) => appendFileSync('events.jsonl', JSON.stringify(event) + '\\n') } } };`,
    'a.spec.ts': `import { test, expect } from '@ferridriver/test';
test.beforeAll(() => {});
test('passes @smoke', { annotation: { type: 'issue', description: '7' } }, async () => {
  console.log('out'); console.error('err');
  await test.step('outer', () => test.step('inner', () => {}));
  await test.info().attach('note', { body: 'hello', contentType: 'text/plain' });
});
test('fails', async () => { await test.step('breaks', () => { expect({ a: 1 }).toEqual({ a: 2 }); }); });
test.skip('is skipped', () => {});
test.describe('group', () => { test.afterAll(() => { throw new Error('after'); }); test('member', () => {}); });
`,
  });
  const result = await run(['test', '--no-inherit'], { cwd });
  assert.equal(result.code, 1, result.text);
  const events = (await readFile(join(cwd, 'events.jsonl'), 'utf8')).trim().split('\n').map(line => JSON.parse(line));
  const seen = new Set(events.map(event => event.type));
  for (const type of ['runStarted', 'workerStarted', 'testStarted', 'stepStarted', 'stepFinished', 'testOutput', 'testFinished', 'workerFinished', 'runFinished'])
    assert.ok(seen.has(type), `${type}: ${[...seen]}`);

  const packages = join(repo, 'crates/ferridriver-types/packages');
  await writeFile(join(cwd, 'events.ts'), `import type { ReporterEvent } from '@ferridriver/extension';
export const events: ReporterEvent[] = ${JSON.stringify(events, null, 1)};\n`);
  await writeFile(join(cwd, 'tsconfig.json'), JSON.stringify({
    compilerOptions: { strict: true, noEmit: true, skipLibCheck: true, module: 'esnext', moduleResolution: 'bundler', target: 'es2022', types: [],
      paths: { '@ferridriver/*': [`${packages}/*/index.d.ts`] } },
    files: ['events.ts'],
  }));
  const checked = await commands.run('probe', { command: `cd ${quote(join(repo, 'tests'))} && bun x tsc -p ${quote(join(cwd, 'tsconfig.json'))} 2>&1; echo "exit $?"` });
  const said = typeof checked === 'string' ? checked : checked.stdout;
  assert.match(said, /exit 0/, said);
});
