// What `[browser]` says of every page a host opens, on each engine.
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { test } from '@ferridriver/test';
import { McpClient, isError, ok } from './mcp-client.mjs';
import { fixtureServer, passed, run, workspace } from './support.mjs';

const BACKENDS = ['cdp-pipe', 'cdp-ws', 'juggler', 'bidi', 'webkit'];
const ENGINES = { 'cdp-pipe': 'chromium', 'cdp-ws': 'chromium', juggler: 'firefox', bidi: 'firefox', webkit: 'webkit' };
/** Those that can be given an authority to trust. */
const TRUSTING = ['cdp-pipe', 'cdp-ws', 'juggler'];

async function served(backend, toml, body) {
  const root = await workspace({ 'ferridriver.toml': toml });
  const client = await McpClient.launch(backend, join(root, 'ferridriver.toml'));
  try { return await body(client); } finally { await client.close(); }
}

const endpoints = async base => (await fetch(`${base}/fx/endpoints`)).json();

/** What a page is told of a server whose authority the browser may not know. */
const visit = `
  try { await page.goto(args[0], { timeout: 10000 }); } catch (error) { return 'refused: ' + error.message; }
  return page.textContent('body');
`;

for (const backend of BACKENDS) {
  test(`${backend}: the headers of the config go with every request`, async () => {
    await fixtureServer(async base => {
      await served(backend, '[browser.extraHTTPHeaders]\nx-acme = "from the config"\n', async client => {
        const [page, api] = await client.script(`
          await page.goto(args[0]);
          const seen = JSON.parse(await page.textContent('body'));
          return [seen, await (await context.request.get(args[0])).json()];
        `, [`${base}/_api/headers`]);
        assert.match(JSON.stringify(page), /from the config/);
        assert.match(JSON.stringify(api), /from the config/);
      });
    });
  });

  test(`${backend}: certificates of nobody's are taken where the config says so`, async () => {
    await fixtureServer(async base => {
      const { tls } = await endpoints(base);
      assert.match(await served(backend, '', client => client.script(visit, [tls])), /^refused: /);
      const toml = '[browser]\nignoreHTTPSErrors = true\ncaCerts = ["nowhere.pem"]\n';
      assert.equal(await served(backend, toml, client => client.script(visit, [tls])), 'secured!!');
    });
  });
}

for (const backend of TRUSTING) {
  test(`${backend}: an authority of the config is trusted from the first page`, async () => {
    await fixtureServer(async base => {
      const { tls, tlsAuthority } = await endpoints(base);
      const root = await workspace({
        'authority.pem': tlsAuthority,
        'ferridriver.toml': '[browser]\ncaCerts = ["authority.pem"]\n',
        'trust.spec.ts': `import { test, expect } from '@ferridriver/test';
          test('trusts', async ({ page }) => {
            await page.goto('${tls}');
            await expect(page.locator('body')).toHaveText('secured!!');
          });`,
      });
      const client = await McpClient.launch(backend, join(root, 'ferridriver.toml'));
      try {
        assert.equal(await client.script(visit, [tls]), 'secured!!');
        assert.equal(await client.script('return (await context.request.get(args[0])).text();', [tls]), 'secured!!');
      } finally {
        await client.close();
      }
      passed(await run(['test', '--headless', '--backend', backend, '-c', 'ferridriver.toml', '--no-inherit'], { cwd: root }));
    });
  });
}

for (const backend of BACKENDS.filter(backend => !TRUSTING.includes(backend))) {
  test(`${backend}: an authority it cannot be told of is refused, not ignored`, async () => {
    await fixtureServer(async base => {
      const { tls, tlsAuthority } = await endpoints(base);
      const toml = `[browser]\ncaCerts = [${JSON.stringify(tlsAuthority)}]\n`;
      await served(backend, toml, async client => {
        const answer = await client.call('navigate', { url: tls });
        assert.ok(isError(answer), JSON.stringify(answer));
        assert.match(JSON.stringify(answer), new RegExp(`caCerts: ${ENGINES[backend]} .*ignoreHTTPSErrors`));
      });
    });
  });
}

test('juggler: a kept profile trusts an authority, and opens without it again', async () => {
  await fixtureServer(async base => {
    const { tls, tlsAuthority } = await endpoints(base);
    const profile = await workspace({});
    const kept = `[browser]\nuserDataDir = ${JSON.stringify(profile)}\n`;
    const trusting = `${kept}caCerts = [${JSON.stringify(tlsAuthority)}]\n`;
    assert.equal(await served('juggler', trusting, client => client.script(visit, [tls])), 'secured!!');
    await served('juggler', kept, async client => ok(await client.call('navigate', { url: `${base}/fx/landed` })));
  });
});

for (const [name, type, options] of [
  ['chromium', () => chromium(), {}],
  ['firefox', () => firefox(), {}],
  ['stock firefox', () => firefox(), { channel: 'moz-firefox' }],
  ['webkit', () => webkit(), {}],
]) {
  test(`${name}: a persistent context takes a certificate of nobody's only when asked`, async () => {
    await fixtureServer(async base => {
      const { tls } = await endpoints(base);
      for (const ignoreHTTPSErrors of [undefined, true]) {
        const context = await type().launchPersistentContext('', { headless: true, ignoreHTTPSErrors, ...options });
        try {
          const page = await context.newPage();
          if (ignoreHTTPSErrors) assert.equal((await page.goto(tls))?.status(), 200);
          else await assert.rejects(page.goto(tls));
        } finally {
          await context.close();
        }
      }
    });
  });
}
