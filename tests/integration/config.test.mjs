import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { test } from '@ferridriver/test';
import { passed, run, workspace } from './support.mjs';

test('config truncates a long Unicode value without splitting a character', async () => {
  const cwd = await workspace({
    'ferridriver.toml': `[mcp.server]\ninstructions = ${JSON.stringify('→ ferridriver → drive the browser → '.repeat(12))}\n`,
  });
  const result = await run(['config', '--no-inherit'], { cwd });
  passed(result);
  assert.match(result.stdout, /mcp.server.instructions/);
  assert.match(result.stdout, /chars\)/);
});

test('doctor inspects sandbox roots without creating them', async () => {
  const cwd = await workspace({ 'ferridriver.toml': 'scripting.root = "./scripts"\nartifacts.dir = "./out"\n' });
  const result = await run(['doctor', '--no-inherit'], { cwd });
  assert.match(result.stdout, /sandbox roots/);
  for (const path of ['scripts', 'out']) assert.equal(existsSync(join(cwd, path)), false, result.text);
});

test('doctor tells what each configured browser lacks', async () => {
  const cwd = await workspace({
    'ferridriver.toml': '[browser]\nbrowser = "chromium"\n[browser.instances.light]\nbrowser = "lightpanda"\n',
  });
  const result = await run(['doctor', '--json', '--no-inherit'], { cwd });
  const told = JSON.parse(result.stdout).filter(({ check }) => check === 'abilities').map(({ detail }) => detail);
  assert.equal(told.length, 2, result.text);
  assert.match(told[0], /^default: Chromium( \(.+\))? over cdp.*, level 5 of 5/);
  assert.match(told[1], /^light: Lightpanda( \(.+\))? over cdp.*, level 1 of 5; lacks dialogs, .*timezone.*coverage/);
});

test('doctor rejects two instances sharing a profile and explains the fix', async () => {
  const cwd = await workspace({
    'ferridriver.toml': `[browser]
      userDataDir = "/tmp/ferridriver-shared-profile"
      [browser.instances.staging]
      args = []
      [browser.instances.dev]
      args = []
    `,
  });
  const result = await run(['doctor', '--instances', '--no-inherit'], { cwd });
  assert.notEqual(result.code, 0, result.text);
  assert.match(result.stdout, /both launch with profile/);
  assert.ok(result.stdout.includes('${INSTANCE}'), result.text);
});

test('instance placeholders resolve to distinct profile directories', async () => {
  const cwd = await workspace({});
  await writeFile(join(cwd, 'ferridriver.toml'), `[browser]
    userDataDir = ${JSON.stringify(join(cwd, 'profiles', '${INSTANCE}'))}
    [browser.instances.staging]
    args = []
    [browser.instances.dev]
    args = []
  `);
  const result = await run(['doctor', '--instances', '--no-inherit'], { cwd });
  assert.doesNotMatch(result.stdout, /both launch with profile/);
  for (const name of ['staging', 'dev']) assert.ok(result.stdout.includes(join(cwd, 'profiles', name)), result.text);
});

test('an appended array reports every contributing configuration layer', async () => {
  const cwd = await workspace({
    'base.toml': '[browser]\nargs = ["--from-base"]\n',
    'ferridriver.toml': 'extends = "./base.toml"\n[browser]\nargs = ["--from-project"]\n',
  });
  const result = await run(['config', '--no-inherit'], { cwd });
  passed(result);
  const line = result.stdout.split('\n').find(line => line.includes('browser.args'));
  assert.ok(line, result.text);
  assert.match(line, /base.toml/);
  assert.match(line, /ferridriver.toml/);
});

test('config names a shadowed configuration file', async () => {
  const cwd = await workspace({
    'ferridriver.toml': '[test]\nworkers = 3\n',
    'ferridriver.yaml': 'test:\n  workers: 9\n',
  });
  const result = await run(['config', '--no-inherit'], { cwd });
  assert.match(result.stdout, /also present and ignored/);
  assert.match(result.stdout, /ferridriver.yaml/);
});
