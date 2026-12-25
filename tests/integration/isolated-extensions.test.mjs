import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { writeFile } from 'node:fs/promises';
import { expect, test } from '@ferridriver/test';
import { workspace } from './support.mjs';
import { McpClient, dataUrl, isError, ok } from './mcp-client.mjs';

const ACME = `import { writeFileSync } from 'node:fs';
import { defineExtension } from '@ferridriver/extension';
let calls = 0;
let stopped = 'nothing was stopped';
export default defineExtension({
  name: 'acme',
  permissions: { page: 'control', write: ['started'] },
  settings: { type: 'object', properties: { region: { type: 'string' } }, required: ['region'] },
  tools: {
    title: {
      title: 'Page title', description: 'The title, shouted', hints: { readOnly: true, openWorld: false },
      input: { type: 'object', properties: { mark: { type: 'string' } }, required: ['mark'], additionalProperties: false },
      output: { type: 'object', properties: { title: { type: 'string' } }, required: ['title'] },
      run: async ({ input, page, settings }) =>
        ({ title: (await page.title()).toUpperCase() + input.mark, region: settings.region, calls: ++calls }),
    },
    wrong: { description: 'Not what it says', output: { type: 'object', required: ['id'] }, run: () => ({}) },
    fails: { description: 'Throws', run: () => { throw new TypeError('no such user'); } },
    waits: {
      description: 'Until it is stopped',
      run: ({ signal }) => new Promise((resolve) => {
        signal.addEventListener('abort', () => { stopped = 'cleaned up'; resolve(); });
        writeFileSync(import.meta.dirname + '/started', '');
      }),
    },
    stopped: { description: 'What the last stop did', run: () => stopped },
    reach: { description: 'What it was not given', run: () => [typeof fetch, typeof process, typeof tools].join() },
  },
});
`;
const PACKAGE = {
  'node_modules/@acme/audit/package.json':
    '{ "name": "@acme/audit", "version": "1.0.0", "type": "module", "exports": "./index.mjs" }',
  'node_modules/@acme/audit/index.mjs':
    "export default { name: 'audit', permissions: { net: ['api.example.com'] }, tools: { check: { description: 'Check', run: () => 'checked' } } };",
};

async function serve(config, files = {}) {
  const root = await workspace({ 'ferridriver.toml': config, 'acme.ts': ACME, ...PACKAGE, ...files });
  return { root, client: await McpClient.launch('cdp-pipe', `${root}/ferridriver.toml`) };
}
const text = response => response.result.content[0].text;
const names = async client => ok(await client.request('tools/list', {})).result.tools.map(tool => tool.name);
const list = async (client, args) => JSON.parse(text(ok(await client.call('ferridriver_extensions', args))));

const CONFIG = '[extensions.acme]\npath = "./acme.ts"\nsettings = { region = "eu" }\n';

test('an extension adds tools that act on the page of the session', async () => {
  const { client } = await serve(CONFIG);
  try {
    const tools = ok(await client.request('tools/list', {})).result.tools;
    const listed = tools.find(tool => tool.name === 'acme_title');
    assert.equal(listed.title, 'Page title');
    assert.deepEqual(listed.annotations, { readOnlyHint: true, openWorldHint: false });
    assert.deepEqual(Object.keys(listed.inputSchema.properties).sort(), ['mark', 'session']);
    assert.deepEqual(listed.outputSchema.required, ['title']);

    ok(await client.call('navigate', { url: dataUrl('<title>first</title>') }));
    ok(await client.call('navigate', { url: dataUrl('<title>second</title>'), session: 'default:other' }));
    const call = args => client.call('acme_title', { mark: '!', ...args });
    assert.deepEqual(ok(await call()).result.structuredContent, { title: 'FIRST!', region: 'eu', calls: 1 });
    assert.deepEqual(ok(await call()).result.structuredContent, { title: 'FIRST!', region: 'eu', calls: 2 });
    assert.deepEqual(ok(await call({ session: 'default:other' })).result.structuredContent,
      { title: 'SECOND!', region: 'eu', calls: 1 });

    for (const [name, args, said] of [
      ['acme_title', { mark: 1 }, /is not of type "string"/],
      ['acme_wrong', {}, /returned what its `output` does not allow.*"id"/],
      ['acme_fails', {}, /TypeError: no such user/],
    ]) {
      const refused = await client.call(name, args);
      assert.equal(isError(refused), true, name);
      assert.match(text(refused), said);
    }
    assert.equal(text(ok(await client.call('acme_reach'))), 'undefined,undefined,undefined');
  } finally { await client.close(); }
});

test('a cancelled call lets the extension clean up', async () => {
  const { root, client } = await serve(CONFIG);
  try {
    const waiting = client.call('acme_waits');
    await expect.poll(() => existsSync(`${root}/started`)).toBe(true);
    await client.send({ method: 'notifications/cancelled', params: { requestId: client.id } });
    // The next call of the session starts when that one has ended.
    assert.equal(text(ok(await client.call('acme_stopped'))), 'cleaned up');
    waiting.catch(() => {});
    client.pending.clear();
  } finally { await client.close(); }
});

test('an installed package has what it was granted, and the report says what is missing', async () => {
  const audit = '[extensions.audit]\npath = "@acme/audit"\n';
  const refused = await serve(audit);
  try {
    assert.equal((await names(refused.client)).includes('audit_check'), false);
    const [error] = (await list(refused.client)).errors;
    assert.equal(error.source, 'audit');
    assert.match(error.error, /not granted: net `api\.example\.com`.*\[extensions\.audit\]/);
  } finally { await refused.client.close(); }

  const { client } = await serve(`${audit}allow = { net = ["api.example.com"] }\n`);
  try {
    assert.equal(text(ok(await client.call('audit_check'))), 'checked');
    const report = await list(client);
    assert.deepEqual(report.errors, []);
    assert.deepEqual(report.extensions[0].permissions, { net: ['api.example.com'] });
  } finally { await client.close(); }
});

test('an edited extension is reloaded with the browser still open', async () => {
  const { root, client } = await serve(CONFIG);
  try {
    ok(await client.call('navigate', { url: dataUrl('<title>kept</title>') }));
    assert.equal(ok(await client.call('acme_title', { mark: '?' })).result.structuredContent.title, 'KEPT?');
    await writeFile(`${root}/acme.ts`, ACME.replace('toUpperCase()', 'repeat(2)').replace('    stopped: {', '    added: {'));
    const { reloaded } = await list(client, { action: 'reload' });
    assert.deepEqual([reloaded.added, reloaded.removed], [['acme_added'], ['acme_stopped']]);
    assert.equal(ok(await client.call('acme_title', { mark: '?' })).result.structuredContent.title, 'keptkept?');
  } finally { await client.close(); }
});
