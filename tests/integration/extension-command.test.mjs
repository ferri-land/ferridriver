import assert from 'node:assert/strict';
import { chmod, mkdir, readFile, writeFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { test } from '@ferridriver/test';
import { passed, quote, run, workspace } from './support.mjs';

async function project(permissions = '{}') {
  return workspace({
    'pkg/package.json': JSON.stringify({ name: '@acme/ext', type: 'module', exports: './src/tool.ts' }),
    'pkg/src/lib/shared.ts': "export const TITLE = 'Shared title';",
    'pkg/src/tool.ts': `import { TITLE } from './lib/shared';
      export default { name: 'acme', permissions: ${permissions}, tools: { look: { title: TITLE, description: 'p', run: () => 1 } } };`,
  });
}
async function checker(cwd, output = '', code = 0) {
  const path = join(cwd, 'stub-tsc');
  await writeFile(join(cwd, 'stub-stdout.txt'), output);
  await writeFile(path, `#!/bin/sh\nprintf '%s\\n' "$@" > ${quote(join(cwd, 'argv.txt'))}\nfor a in "$@"; do case "$a" in *tsconfig.json) cp "$a" ${quote(join(cwd, 'tsconfig.copy.json'))};; esac; done\ncat ${quote(join(cwd, 'stub-stdout.txt'))}\nexit ${code}\n`);
  await chmod(path, 0o755);
  return { FERRIDRIVER_TSC: path };
}
const check = (cwd, env, extra = []) => run(['ext', 'check', './pkg', '--no-inherit', ...extra], { cwd, env });

test('a check reports an extension with its tools and typechecks its module with native declarations', async () => {
  const cwd = await project();
  const result = await check(cwd, await checker(cwd));
  passed(result);
  assert.match(result.stdout, /acme .*src\/tool\.ts/);
  assert.match(result.stdout, /tools: acme_look/);
  assert.ok(!result.stdout.includes('shared.ts'));
  const argv = await readFile(join(cwd, 'argv.txt'), 'utf8');
  assert.ok(argv.includes('--noEmit'));
  assert.ok(argv.split('\n').some(line => line.endsWith('tsconfig.json')));
  const config = await readFile(join(cwd, 'tsconfig.copy.json'), 'utf8');
  assert.ok(config.includes('src/tool.ts'));
  assert.ok(config.includes('@ferridriver/extension/index.d.ts'));
  assert.ok(config.includes(join(cwd, 'pkg/tsconfig.json')) || !config.includes('extends'));
});

test('extension type errors fail the command and remain visible beside loaded tool registrations', async () => {
  const cwd = await project();
  const result = await check(cwd, await checker(cwd, "src/tool.ts(2,10): error TS2339: Property 'put' does not exist on type 'Vars'.", 1));
  assert.notEqual(result.code, 0);
  for (const text of ['error TS2339', 'acme_look']) assert.ok(result.stdout.includes(text), result.text);
});

test('the explicit no-typecheck option reports the omission and never invokes the compiler', async () => {
  const cwd = await project();
  const result = await check(cwd, await checker(cwd, 'error: should not run', 1), ['--no-typecheck']);
  passed(result);
  assert.ok(result.stdout.includes('not checked: --no-typecheck'));
  assert.equal(existsSync(join(cwd, 'argv.txt')), false);
});

test('an absent compiler is reported with installation instructions instead of claiming type verification', async () => {
  const cwd = await project();
  const path = join(cwd, 'empty-bin');
  await mkdir(path);
  const result = await check(cwd, { PATH: path }, ['--json']);
  const report = JSON.parse(result.stdout);
  for (const text of ['no TypeScript compiler available', 'typescript', 'FERRIDRIVER_TS_DOWNLOAD']) assert.ok(report.types.skipped.includes(text), result.text);
  assert.equal(report.types.checker, null);
  assert.equal(report.ok, true);
});

test('finding a package runner does not authorize downloading a compiler', async () => {
  const cwd = await project();
  const path = join(cwd, 'fake-bin');
  await mkdir(path);
  const npx = join(path, 'npx');
  await writeFile(npx, `#!/bin/sh\necho called >> ${quote(join(cwd, 'npx-called.txt'))}\nexit 0\n`);
  await chmod(npx, 0o755);
  await check(cwd, { PATH: path }, ['--json']);
  assert.equal(existsSync(join(cwd, 'npx-called.txt')), false);
});

test('a check fails for what an extension asks and was not granted', async () => {
  const root = await workspace({
    'node_modules/@acme/audit/package.json': '{ "name": "@acme/audit", "type": "module", "exports": "./index.mjs" }',
    'node_modules/@acme/audit/index.mjs': "export default { name: 'audit', permissions: { run: ['git'] } };",
    'ferridriver.toml': '[extensions]\naudit = "@acme/audit"\n',
  });
  const result = await run(['ext', 'check', '--no-inherit', '--no-typecheck', '--json'], { cwd: root });
  assert.notEqual(result.code, 0);
  const report = JSON.parse(result.stdout);
  assert.equal(report.ok, false);
  assert.equal(report.errors[0].extension, 'audit');
  assert.match(report.errors[0].error, /not granted: run `git`/);
});

test('a command of an extension is run with its arguments, and its failure is one', async () => {
  const cwd = await workspace({
    'ferridriver.toml': '[extensions]\nacme = "./acme.ts"\n',
    'acme.ts': `export default { name: 'acme', commands: { deploy: { description: 'Deploy', run: ({ args }) => {
      if (!args.length) throw new Error('where to?');
      return { deployed: args };
    } } } };`,
  });
  const deploy = (...args) => run(['ext', '--no-inherit', 'run', 'acme', 'deploy', ...args], { cwd });
  const result = await deploy('staging', '--dry');
  passed(result);
  assert.deepEqual(JSON.parse(result.stdout), { deployed: ['staging', '--dry'] });
  const failed = await deploy();
  assert.notEqual(failed.code, 0);
  assert.match(failed.text, /where to\?/);
  const unknown = await run(['ext', '--no-inherit', 'run', 'acme', 'nope'], { cwd });
  assert.match(unknown.text, /no command `nope`; it has: deploy/);
});

test('once it is locked an installed extension loads only as it was, and the own code as it is', async () => {
  const module = (said) => `import { said } from './lib.mjs';
    export default { name: 'audit', tools: { say: { description: 'Say', run: () => said } } }; // ${said}`;
  const cwd = await workspace({
    'node_modules/@acme/audit/package.json': '{ "name": "@acme/audit", "type": "module", "exports": "./index.mjs" }',
    'node_modules/@acme/audit/index.mjs': module('one'),
    'node_modules/@acme/audit/lib.mjs': "export const said = 'one';",
    'own.ts': "export default { name: 'own' };",
    'ferridriver.toml': '[extensions]\naudit = "@acme/audit"\nown = "./own.ts"\n',
  });
  const say = () => run(['run', '--no-inherit', '--json', '-e', 'return await tools.audit_say();'], { cwd });
  passed(await run(['ext', '--no-inherit', 'lock'], { cwd }));
  const lock = JSON.parse(await readFile(join(cwd, 'ferridriver.lock'), 'utf8'));
  assert.deepEqual(Object.keys(lock.extensions), ['audit']);
  await writeFile(join(cwd, 'own.ts'), "export default { name: 'own', tools: {} };");
  assert.equal(JSON.parse((await say()).stdout).value, 'one');

  await writeFile(join(cwd, 'node_modules/@acme/audit/lib.mjs'), "export const said = 'two';");
  const changed = await say();
  assert.notEqual(changed.code, 0);
  assert.match(changed.text, /audit: its code is not what ferridriver\.lock has/);
  passed(await run(['ext', '--no-inherit', 'lock'], { cwd }));
  assert.equal(JSON.parse((await say()).stdout).value, 'two');
});

test('ext types generates resolvable declaration packages for extensions and tests', async () => {
  const cwd = await workspace({});
  const out = join(cwd, 'node_modules');
  passed(await run(['ext', 'types', '--out', out, '--no-inherit'], { cwd }));
  for (const name of ['@ferridriver/extension', '@ferridriver/test']) {
    const declarations = await readFile(join(out, name, 'index.d.ts'), 'utf8');
    assert.ok(declarations.length > 0);
    const manifest = await readFile(join(out, name, 'package.json'), 'utf8');
    assert.ok(manifest.includes(name));
    assert.ok(manifest.includes('index.d.ts'));
  }
  const declaration = await readFile(join(out, '@ferridriver/extension/index.d.ts'), 'utf8');
  assert.ok(declaration.includes('function defineExtension'));
});
