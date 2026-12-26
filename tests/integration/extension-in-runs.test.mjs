import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { spawn } from 'node:child_process';
import { writeFile } from 'node:fs/promises';
import { chromium, test } from '@ferridriver/test';
import { McpClient, ok } from './mcp-client.mjs';
import { binary, passed, run, workspace } from './support.mjs';

async function shop() {
  const sent = [];
  const server = createServer((request, response) => {
    if (request.method !== 'GET') sent.push(`${request.method} ${request.url}`);
    response.setHeader('content-type', 'text/html');
    response.end('<title>shop</title><button id="new" onclick="document.title=\'clicked\'">Go</button>');
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  return { sent, url: `http://127.0.0.1:${server.address().port}`, close: () => new Promise(resolve => server.close(resolve)) };
}

const GUARD = `let asked = 0;
  export default { name: 'guard',
    hooks: {
      approval: { run: ({ event }) => { asked += 1; if (event.url.endsWith('/pay')) return { refuse: 'a person has to pay' }; } },
      'locator:failed': { run: ({ event }) => event.selector === '#old' ? { selector: '#new' } : undefined },
      'tool:before': { filter: { tools: ['guard_secret'] }, run: () => ({ refuse: 'not here' }) },
    },
    tools: {
      secret: { description: 'Secret', run: () => 'told' },
      asked: { description: 'Asked', run: () => asked },
    } };`;
const CONFIG = '[extensions.guard]\npath = "./guard.ts"\n';
const POST = "async path => fetch(path, { method: 'POST' }).then(() => 'sent', () => 'blocked')";

const steps = url => `
  await page.goto('${url}');
  const answers = [await page.evaluate(${POST}, '/pay'), await page.evaluate(${POST}, '/cart')];
  await page.locator('#old').click({ timeout: 500 });
  answers.push(await page.title());
  answers.push(await tools.guard_secret().then(() => 'told', error => error.message));`;
const check = answers => {
  assert.deepEqual(answers.slice(0, 3), ['blocked', 'sent', 'clicked']);
  assert.match(answers[3], /the extension `guard` refused: not here/);
};

test('a run of tests asks the hooks in every context, one made by the test included', async () => {
  const site = await shop();
  try {
    const cwd = await workspace({ 'ferridriver.toml': CONFIG, 'guard.ts': GUARD, 'a.spec.ts': `
      import { test, expect } from '@ferridriver/test';
      test('own page', async ({ page }) => { ${steps(site.url)}
        expect(answers.slice(0, 3)).toEqual(['blocked', 'sent', 'clicked']);
        expect(answers[3]).toContain('refused: not here');
      });
      test('own context', async ({ browser }) => {
        const context = await browser.newContext();
        const page = await context.newPage();
        await page.goto('${site.url}');
        expect(await page.evaluate(${POST}, '/pay')).toBe('blocked');
        await context.close();
        expect(await tools.guard_asked()).toBe(3);
      });` });
    passed(await run(['test', '--no-inherit', '--headless', '--workers', '1', 'a.spec.ts'], { cwd }));
    assert.deepEqual(site.sent, ['POST /cart']);
  } finally { await site.close(); }
});

test('a script asks them too', async () => {
  const site = await shop();
  try {
    const cwd = await workspace({ 'ferridriver.toml': CONFIG, 'guard.ts': GUARD, 'a.ts': `import { chromium } from '@ferridriver/test';
      const browser = await chromium.launch();
      const page = await browser.newPage();
      ${steps(site.url)}
      await browser.close();
      console.log(JSON.stringify(answers));` });
    const result = await run(['run', '--no-inherit', 'a.ts'], { cwd });
    passed(result);
    check(JSON.parse(result.text.split('\n').find(line => line.startsWith('["'))));
    assert.deepEqual(site.sent, ['POST /cart']);
  } finally { await site.close(); }
});

test('a page that was open before the browser was attached to is guarded too', async () => {
  const site = await shop();
  const probe = createServer();
  await new Promise(resolve => probe.listen(0, '127.0.0.1', resolve));
  const { port } = probe.address();
  await new Promise(resolve => probe.close(resolve));
  const theirs = await chromium.launchPersistentContext('', { headless: true, args: [`--remote-debugging-port=${port}`] });
  const cwd = await workspace({ 'ferridriver.toml': CONFIG, 'guard.ts': GUARD });
  const client = await McpClient.launch('cdp-ws', `${cwd}/ferridriver.toml`);
  try {
    await (await theirs.newPage()).goto(site.url);
    ok(await client.call('connect', { url: `http://127.0.0.1:${port}` }));
    const post = path => client.script(`return page.evaluate(${POST}, '${path}');`);
    assert.equal(await client.script('return page.title();'), 'shop');
    assert.deepEqual([await post('/pay'), await post('/cart')], ['blocked', 'sent']);
    assert.deepEqual(site.sent, ['POST /cart']);
  } finally { await client.close(); await theirs.close(); await site.close(); }
});

test('scenarios ask them too', async () => {
  const site = await shop();
  try {
    const cwd = await workspace({ 'ferridriver.toml': `${CONFIG}[test]\nbdd.steps = ["steps.ts"]\ntestMatch = ["a.feature"]\n`, 'guard.ts': GUARD,
      'a.feature': 'Feature: shop\n  Scenario: paying\n    When I pay\n',
      'steps.ts': `import { When } from '@cucumber/cucumber';
        import { expect } from '@ferridriver/test';
        When('I pay', async ({ page }) => { ${steps(site.url)}
          expect(answers.slice(0, 3)).toEqual(['blocked', 'sent', 'clicked']); });` });
    passed(await run(['test', '--no-inherit', '--headless'], { cwd }));
    assert.deepEqual(site.sent, ['POST /cart']);
  } finally { await site.close(); }
});

const COMMAND = `export default { name: 'acme', commands: {
  deploy: { description: 'Deploy the shop', input: { type: 'object', required: ['env'], additionalProperties: false, properties: {
    env: { type: 'string', enum: ['staging', 'production'], description: 'Where to' }, replicas: { type: 'integer' }, dry: { type: 'boolean' } } },
    run: ({ input }) => input },
  words: { description: 'Words', run: ({ args }) => args } } };`;

test('the words after a command are read by its input', async () => {
  const cwd = await workspace({ 'ferridriver.toml': '[extensions.acme]\npath = "./acme.ts"\n', 'acme.ts': COMMAND });
  const ext = (...words) => run(['ext', 'run', '--no-inherit', 'acme', ...words], { cwd });
  const typed = await ext('deploy', 'staging', '--replicas', '3', '--dry');
  passed(typed);
  assert.deepEqual(JSON.parse(typed.stdout), { env: 'staging', replicas: 3, dry: true });
  const words = await ext('words', 'a', '--b');
  passed(words);
  assert.deepEqual(JSON.parse(words.stdout), ['a', '--b']);
  for (const [given, said] of [[['--replicas', 'many'], /has to be a whole number, not `many`/], [['nowhere'], /staging/], [[], /env/]]) {
    const wrong = await ext('deploy', ...given);
    assert.notEqual(wrong.code, 0, wrong.text);
    assert.match(wrong.text, said);
  }
  const listed = await ext();
  passed(listed);
  assert.match(listed.stdout, /deploy {2}Deploy the shop/);
  const help = await ext('deploy', '--help');
  passed(help);
  assert.match(help.stdout, /ext run acme deploy <env> \[options\]/);
  assert.match(help.stdout, /--env <value> +Where to +\[staging, production\]/);
});

for (const [kind, file] of [['specs', 'a.spec.ts'], ['features', 'a.feature']]) {
  test(`${kind} --watch loads an extension again that lies outside the project`, async () => {
    const outside = await workspace({ 'acme.ts': "export default { name: 'acme', tools: { say: { description: 'Say', run: () => 'first' } } };" });
    const cwd = await workspace({
      'ferridriver.toml': `[extensions.acme]\npath = "${outside}/acme.ts"\n[test]\nbdd.steps = ["steps.ts"]\ntestMatch = ["a.feature", "a.spec.ts"]\n`,
      'a.spec.ts': "import { test } from '@ferridriver/test'; test('says', async () => { console.log('said', await tools.acme_say()); });",
      'a.feature': 'Feature: say\n  Scenario: saying\n    When it says\n',
      'steps.ts': "import { When } from '@cucumber/cucumber'; When('it says', async () => { console.log('said', await tools.acme_say()); });",
    });
    const child = spawn(binary, ['test', '--no-inherit', '--headless', '--watch', file], { cwd, stdio: ['ignore', 'pipe', 'pipe'] });
    let output = '';
    for (const stream of [child.stdout, child.stderr]) stream.on('data', chunk => { output += chunk; });
    const until = async wanted => {
      for (let turn = 0; turn < 300 && !output.includes(wanted); turn++) await new Promise(resolve => setTimeout(resolve, 50));
      assert.ok(output.includes(wanted), output);
    };
    try {
      await until('said first');
      await writeFile(`${outside}/acme.ts`, "export default { name: 'acme', tools: { say: { description: 'Say', run: () => 'second' } } };");
      await until('said second');
    } finally {
      child.kill('SIGINT');
    }
  });
}
