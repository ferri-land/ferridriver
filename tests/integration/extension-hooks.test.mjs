import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { writeFile } from 'node:fs/promises';
import { test } from '@ferridriver/test';
import { workspace } from './support.mjs';
import { McpClient, dataUrl, isError, ok } from './mcp-client.mjs';

const text = response => response.result.content[0].text;

async function serve(source) {
  const root = await workspace({ 'ferridriver.toml': '[extensions.guard]\npath = "./guard.ts"\n', 'guard.ts': source });
  return { root, client: await McpClient.launch('cdp-pipe', `${root}/ferridriver.toml`) };
}

async function site(body) {
  const sent = [];
  const server = createServer((request, response) => {
    if (request.method !== 'GET') sent.push(`${request.method} ${request.url}`);
    response.setHeader('content-type', 'text/html');
    response.end(body);
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  return { sent, url: `http://127.0.0.1:${server.address().port}`, close: () => new Promise(resolve => server.close(resolve)) };
}

test('approval keeps a request from being sent, also one that its own tool makes', async () => {
  const shop = await site('<title>shop</title>');
  const { client } = await serve(`const asked = [];
    export default { name: 'guard', permissions: { page: 'control' },
      hooks: { approval: { filter: { urls: ['**/pay', '**/cart', '**/throws'] }, run: ({ event }) => {
        asked.push([event.kind, event.method, new URL(event.url).pathname, event.session].join(' '));
        if (event.url.endsWith('/pay')) return { refuse: 'a person has to pay' };
        if (event.url.endsWith('/throws')) throw new Error('broken');
      } } },
      tools: {
        send: { description: 'Send', input: { type: 'object' }, run: ({ page, input }) => page.evaluate(async ([paths]) => {
          const answers = [];
          for (const path of paths) answers.push(await fetch(path, { method: 'POST' }).then(() => 'sent', () => 'blocked'));
          return answers;
        }, [input.paths]) },
        asked: { description: 'Asked', run: () => asked } } };`);
  try {
    ok(await client.call('navigate', { url: shop.url }));
    const answers = ok(await client.call('guard_send', { paths: ['/pay', '/cart', '/throws', '/other'] }));
    assert.deepEqual(JSON.parse(text(answers)), ['blocked', 'sent', 'blocked', 'sent']);
    assert.deepEqual(shop.sent, ['POST /cart', 'POST /other']);
    assert.deepEqual(JSON.parse(text(ok(await client.call('guard_asked')))), [
      'http_mutation POST /pay default:default',
      'http_mutation POST /cart default:default',
      'http_mutation POST /throws default:default',
    ]);
  } finally { await client.close(); await shop.close(); }
});

test('an action that finds nothing is given another selector, an assertion is not', async () => {
  const { client } = await serve(`export default { name: 'guard', hooks: { 'locator:failed': {
    run: ({ event }) => event.selector === '#old' ? { selector: '#new', reason: 'renamed' } : undefined } } };`);
  try {
    ok(await client.call('navigate', { url: dataUrl('<button id="new" onclick="document.title=\'clicked\'">Go</button>') }));
    assert.equal(await client.script("await page.locator('#old').click({ timeout: 500 }); return page.title();"), 'clicked');
    const missed = "return page.locator('#gone').click({ timeout: 300 }).then(() => 'clicked', () => 'missed');";
    assert.equal(await client.script(missed), 'missed');
    const asserted = "return expect(page.locator('#old')).toBeVisible({ timeout: 300 }).then(() => 'seen', () => 'not seen');";
    assert.equal(await client.script(asserted), 'not seen');
  } finally { await client.close(); }
});

test('tools are refused before they run, and heard of after', async () => {
  const guard = refusal => `const heard = [];
    export default { name: 'guard',
      hooks: {
        'tool:before': { filter: { tools: ['nav*', 'ferridriver_extensions'] }, run: ({ event }) => { ${refusal} } },
        'tool:after': { filter: { tools: ['navigate'] }, run: ({ event }) => { heard.push([event.tool, event.ok, typeof event.durationMs].join(' ')); } },
      },
      tools: { heard: { description: 'Heard', run: async () => {
        for (let turn = 0; turn < 100 && !heard.length; turn++) await new Promise((resolve) => setTimeout(resolve, 20));
        return heard;
      } } } };`;
  const { root, client } = await serve(guard("if (event.input.url.includes('secret')) return { refuse: 'not there' };"));
  try {
    const refused = await client.call('navigate', { url: dataUrl('secret') });
    assert.equal(isError(refused), true);
    assert.match(text(refused), /the extension `guard` refused: not there/);
    ok(await client.call('navigate', { url: dataUrl('<title>fine</title>') }));
    assert.deepEqual(JSON.parse(text(ok(await client.call('guard_heard')))), ['navigate true number']);

    for (const [broken, said] of [["throw new Error('broken');", /failed: Error: broken/], ['return false;', /answers nothing or/]]) {
      await writeFile(`${root}/guard.ts`, guard(broken));
      ok(await client.call('ferridriver_extensions', { action: 'reload' }));
      const failed = await client.call('navigate', { url: dataUrl('fine') });
      assert.equal(isError(failed), true);
      assert.match(text(failed), said);
    }
    await writeFile(`${root}/guard.ts`, guard(''));
    ok(await client.call('ferridriver_extensions', { action: 'reload' }));
    ok(await client.call('navigate', { url: dataUrl('fine') }));
  } finally { await client.close(); }
});
