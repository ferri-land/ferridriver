import assert from 'node:assert/strict';
import { test } from '@ferridriver/test';
import { passed, run, workspace } from './support.mjs';

const BROWSERS = [['cdp-pipe', 'chromium'], ['cdp-raw', 'chromium'], ['juggler', 'firefox'], ['bidi', 'firefox'], ['webkit', 'webkit']];
const definition = (name, rest) => `export default { name: '${name}', ${rest} };`;

/** A suite with extensions `a`, `b` and so on, each given by its files. */
async function project(extensions, files, config = '') {
  const all = { ...files };
  let table = '';
  for (const [name, source] of Object.entries(extensions)) {
    for (const [file, text] of Object.entries(typeof source === 'string' ? { 'test.ts': source } : source)) {
      all[`${name}/${file}`] = text;
    }
    all[`${name}/extension.ts`] ??= definition(name, "test: './test.ts'");
    table += `${name} = "./${name}/extension.ts"\n`;
  }
  return workspace({ ...all, 'ferridriver.toml': `[extensions]\n${table}\n[test]\nworkers = 2\n${config}` });
}
const spec = body => ({ 'a.spec.ts': `import { test, expect } from '@ferridriver/test';\n${body}` });
const suite = (cwd, ...args) => run(['test', '--no-inherit', '--headless', ...args], { cwd });
function ran(result, count = 1) {
  passed(result);
  assert.ok(result.text.includes(`${count} passed`), result.text);
}

test('its fixtures reach a test that imports nothing of it, on every browser', async () => {
  const projects = BROWSERS.map(([backend, browser]) => `[[test.projects]]
name = "${backend}"
[test.projects.browser]
browser = "${browser}"
backend = "${backend}"
`).join('');
  const files = spec(`test('has them', async ({ page, deployment }) => {
    await page.goto('about:blank');
    expect(deployment + await page.evaluate(() => 1 + 1)).toBe('staging2');
  });`);
  const fixtures = "export const fixtures = { deployment: async ({}, use) => { await use('staging'); } };";
  ran(await suite(await project({ a: fixtures }, files, projects)), BROWSERS.length);

  const without = await suite(await project({}, files));
  assert.notEqual(without.code, 0);
  assert.ok(without.text.includes('Test has unknown parameter "deployment".'), without.text);
});

test('fixtures of several compose by name, a later one over an earlier', async () => {
  const label = (value) => `export const fixtures = { label: async (${value}, use) => { await use(`;
  const cwd = await project({
    a: `${label('{}')}'first'); }, kept: async ({}, use) => { await use('kept'); } };`,
    b: `${label('{ label }')}label + '+second'); },
      auto: [async ({}, use) => { globalThis.ran = (globalThis.ran ?? 0) + 1; await use(1); }, { auto: true }] };`,
  }, spec(`test('composed', async ({ label, kept }) => {
    expect([label, kept, globalThis.ran]).toEqual(['first+second', 'kept', 1]);
  });`));
  ran(await suite(cwd));
});

test('its matchers, selectors and helpers are of the one test realm', async () => {
  const cwd = await project({ a: `import { test, expect, selectors } from '@ferridriver/test';
    expect.extend({ toBeFortyTwo: (received) => ({ pass: received === 42, message: () => 'not 42' }) });
    await selectors.register('shout', () => ({
      query: (root, text) => [...root.querySelectorAll('*')].find((e) => !e.children.length && e.textContent === text.toLowerCase()) ?? null,
      queryAll: (root, text) => [...root.querySelectorAll('*')].filter((e) => !e.children.length && e.textContent === text.toLowerCase()),
    }));
    globalThis.fromExtension = test;` }, spec(`test('has them', async ({ page }) => {
    expect(42).toBeFortyTwo();
    await page.setContent('<p>hello</p>');
    await expect(page.locator('shout=HELLO')).toHaveCount(1);
    expect(globalThis.fromExtension).toBe(test);
  });`));
  ran(await suite(cwd));
});

test('an import that it answers is one module, for the suite and for itself', async () => {
  const cwd = await project({ a: {
    'extension.ts': definition('a', "test: './test.ts', modules: { 'fake-vendor': './vendor.ts', 'fake-vendor/sub': './vendor.ts' }"),
    'state.ts': 'export const state = { by: [] as string[] };',
    'vendor.ts': `import { state } from './state';
      state.by.push('vendor');
      export { state };
      export const calls: string[] = [];
      export function greet(who: string) { calls.push(who); return 'hello ' + who; }`,
    'test.ts': "import { calls } from 'fake-vendor'; import { state } from './state'; calls.push('from the extension'); state.by.push('test');",
  } }, spec(`import { greet, calls, state } from 'fake-vendor';
    import { calls as same } from 'fake-vendor/sub';
    test('answered', () => {
      expect(greet('world')).toBe('hello world');
      expect(calls).toEqual(['from the extension', 'world']);
      expect(same).toBe(calls);
      expect(require('fake-vendor').calls).toBe(calls);
      expect(require('fake-vendor/sub').calls).toBe(calls);
      expect(state.by).toEqual(['vendor', 'test']);
    });`));
  ran(await suite(cwd));
});

test('two that answer one import are refused, and so is an import of ferridriver itself', async () => {
  const answers = specifier => ({ 'extension.ts': '', 'vendor.ts': 'export {};', specifier });
  const answering = (name, specifier) => ({ ...answers(specifier), 'extension.ts': definition(name, `modules: { '${specifier}': './vendor.ts' }`) });
  const strip = ({ specifier, ...files }) => files;
  const both = await suite(await project({ a: strip(answering('a', 'vendor')), b: strip(answering('b', 'vendor')) }, spec("test('x', () => {});")));
  assert.notEqual(both.code, 0);
  assert.match(both.text, /extensions `a` and `b` both answer `vendor`/);
  const own = await suite(await project({ a: strip(answering('a', '@playwright/test')) }, spec("test('x', () => {});")));
  assert.notEqual(own.code, 0);
  assert.match(own.text, /`@playwright\/test`, which is ferridriver's own/);
});

test('one that throws ends the run and says where in its own source', async () => {
  const result = await suite(await project({ a: "const label: string = 'broken here';\nthrow new Error(label);" }, spec("test('x', () => {});")));
  assert.notEqual(result.code, 0);
  assert.match(result.text, /extension `a`: .*broken here/);
  assert.ok(!result.text.includes('1 passed'), result.text);
});

test('its steps are beside those of the suite, and a file that is both is loaded once', async () => {
  const cwd = await project({ a: "import { Given } from '@cucumber/cucumber'; Given('a step of the extension', () => {});" }, {
    'steps/own.ts': "import { Given } from '@cucumber/cucumber'; Given('a step of the suite', () => {});",
    'features/a.feature': 'Feature: both\n  Scenario: both\n    Given a step of the extension\n    And a step of the suite\n',
  }, 'steps = ["steps/**/*.ts", "a/test.ts"]\nfeatures = ["features/**/*.feature"]\n');
  ran(await run(['bdd', '--no-inherit', '--headless'], { cwd }));
});

test('its config is below the one of the user, which is below the command line', async () => {
  const defaults = { 'extension.ts': definition('a', "config: { test: { testMatch: ['specs/from-extension.spec.ts'] } }") };
  const files = Object.fromEntries(['extension', 'config', 'other'].map(from =>
    [`specs/from-${from}.spec.ts`, "import { test } from '@ferridriver/test'; test('runs', () => {});"]));
  const listed = async (cwd, ...args) => (await suite(cwd, '--list', ...args)).text;
  const bare = await listed(await project({ a: defaults }, files));
  assert.ok(bare.includes('from-extension') && !bare.includes('from-config'), bare);
  const cwd = await project({ a: defaults }, files, 'testMatch = ["specs/from-config.spec.ts"]\n');
  const set = await listed(cwd);
  assert.ok(set.includes('from-config') && !set.includes('from-extension'), set);
  const outside = await listed(cwd, 'specs/from-other.spec.ts');
  assert.ok(!outside.includes('from-other') && !outside.includes('from-extension'), outside);
});

for (const [what, config, said] of [
  ['a key that there is not', "{ test: { testMatchh: ['x'] } }", ['testMatchh', 'a']],
  ['the bundler that compiled it', "{ bundler: { conditions: ['node'] } }", ['bundler', 'compiled']],
]) {
  test(`its config cannot set ${what}`, async () => {
    const cwd = await project({ a: { 'extension.ts': definition('a', `config: ${config}`) } }, spec("test('x', () => {});"));
    const result = await suite(cwd);
    assert.notEqual(result.code, 0);
    for (const word of said) assert.ok(result.text.includes(word), result.text);
  });
}

test('its tools are called from a test and a script, and only data goes over', async () => {
  const tools = `tools: { double: { description: 'Double', input: { type: 'object', properties: { n: { type: 'number' } }, required: ['n'] },
    run: ({ input }) => ({ doubled: input.n * 2, sees: typeof globalThis.secret }) } }`;
  const cwd = await project({ a: { 'extension.ts': definition('a', tools) } }, spec(`globalThis.secret = 'of the test';
    test('calls it', async () => {
      expect(await tools.a_double({ n: 4 })).toEqual({ doubled: 8, sees: 'undefined' });
      await expect(tools.a_double({ n: 'four' })).rejects.toThrow('is not of type "number"');
    });`));
  ran(await suite(cwd));
  const script = await run(['run', '--no-inherit', '--json', '-e', 'return [Object.keys(tools), await tools.a_double({ n: 2 })];'], { cwd });
  passed(script);
  assert.deepEqual(JSON.parse(script.stdout).value, [['a_double'], { doubled: 4, sees: 'undefined' }]);
});

test('a reporter of it hears of the whole run, and one that fails is told of', async () => {
  const reporter = run => ({ 'extension.ts': `import { writeFileSync } from 'node:fs';
    const heard = [];
    ${definition('a', `permissions: { write: ['heard.json'] }, reporters: { log: { run: ({ event, options }) => { ${run} } } }`)}` });
  const config = '[[test.reporter]]\nname = "list"\n[[test.reporter]]\nname = "a_log"\nchannel = "#releases"\n';
  const write = "heard.push(event.type); writeFileSync(import.meta.dirname + '/heard.json', JSON.stringify({ heard, options }));";
  const cwd = await project({ a: reporter(write) }, spec("test('x', () => {});"), config);
  ran(await suite(cwd));
  const { readFile } = await import('node:fs/promises');
  const { heard, options } = JSON.parse(await readFile(`${cwd}/a/heard.json`, 'utf8'));
  assert.equal(heard.at(-1), 'runFinished');
  assert.deepEqual(options, { channel: '#releases' });
  assert.ok(heard.includes('testFinished'), heard.join());

  const broken = await suite(await project({ a: reporter("throw new Error('no such channel');") }, spec("test('x', () => {});"), config));
  assert.match(broken.text, /a_log.*no such channel/);
});
