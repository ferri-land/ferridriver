import assert from 'node:assert/strict';
import { test } from '@ferridriver/test';
import { script } from './support.mjs';

test('script environments default to no variables while exposing inert identity', async () => {
  const { value } = await script(`return { keys: Object.keys(process.env), os: typeof process.platform,
    arch: typeof process.arch, ver: process.version, node: process.versions.node,
    own: process.versions.ferridriver, name: process.release.name };`);
  assert.deepEqual(value.keys, []);
  assert.equal(value.os, 'string');
  assert.equal(value.arch, 'string');
  assert.ok(value.ver.startsWith('v'));
  // The Node release whose behavior is followed; what runs is told by name.
  assert.equal(value.ver, `v${value.node}`);
  assert.equal(value.name, 'ferridriver');
  assert.equal(typeof value.own, 'string');
});

test('script environments expose only declared variables that actually exist', async () => {
  const { value } = await script(`return { allowed: typeof process.env.PATH,
    allowedLen: (process.env.PATH ?? '').length > 0, undeclared: process.env.HOME ?? null,
    missing: process.env.FERRI_DEFINITELY_ABSENT_VAR_xyz ?? null };`, {
    'ferridriver.toml': '[scripting]\nallowEnv = ["PATH", "FERRI_DEFINITELY_ABSENT_VAR_xyz"]\n',
  });
  assert.deepEqual(value, { allowed: 'string', allowedLen: true, undeclared: null, missing: null });
});

test('process.exit throws instead of terminating its script host', async () => {
  const { value } = await script(`try { process.exit(2); return 'no throw'; } catch (error) { return String(error); }`);
  assert.match(value, /process\.exit\(2\) is not available/);
});

test('what a script sets in its environment is its own, and reveals nothing it was not granted', async () => {
  const { value } = await script(`process.env.X = 'y'; const set = process.env.X; delete process.env.X;
    delete process.env.HOME; return { set, gone: process.env.X ?? null, home: process.env.HOME ?? null };`);
  assert.deepEqual(value, { set: 'y', gone: null, home: null });
  assert.equal(process.env.X, undefined);
});

test('stdout and stderr writes are captured with their levels and trimmed newline', async () => {
  const response = await script(`const a = process.stdout.write('hello\\n');
    const b = process.stderr.write('boom'); return { a, b, tty: process.stdout.isTTY };`);
  assert.deepEqual(response.value, { a: true, b: true, tty: false });
  assert.ok(response.console.some(entry => entry.level === 'log' && entry.message === 'hello'));
  assert.ok(response.console.some(entry => entry.level === 'error' && entry.message === 'boom'));
});

test('hrtime provides tuple differences and a monotonic bigint clock', async () => {
  const { value } = await script(`const start = process.hrtime();
    const diff = process.hrtime(start);
    const first = process.hrtime.bigint(); const second = process.hrtime.bigint();
    return { tuple: Array.isArray(start) && start.length === 2,
      diffOk: diff[0] >= 0 && diff[1] >= 0, bigintType: typeof process.hrtime.bigint(), monotonic: second >= first };`);
  assert.deepEqual(value, { tuple: true, diffOk: true, bigintType: 'bigint', monotonic: true });
});

test('nextTick and promise callbacks follow microtask FIFO order', async () => {
  const { value } = await script(`const order = [];
    process.nextTick(() => order.push('nexttick'));
    Promise.resolve().then(() => order.push('promise'));
    await Promise.resolve(); await Promise.resolve(); return order;`);
  assert.deepEqual(value, ['nexttick', 'promise']);
});
