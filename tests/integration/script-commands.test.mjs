import assert from 'node:assert/strict';
import { test } from '@ferridriver/test';
import { observation, runtimeProbe } from './support.mjs';

async function invoke(commands, sources) {
  const { results } = await runtimeProbe([
    { op: 'configure-context', commands },
    ...sources.map(source => ({ op: 'run-session', source })),
  ]);
  observation(results[0]);
  return results.slice(1).map(observation);
}

function value(result) {
  assert.equal(result.status, 'ok', JSON.stringify(result));
  return result.value;
}

function error(result) {
  assert.equal(result.status, 'error', JSON.stringify(result));
  return result.error.message;
}

test('commands pass shell metacharacters literally in argv form', async () => {
  const literal = '$(touch /tmp/ferri_pwned); a && b';
  const [result] = await invoke({ e: { run: ['echo', '${m}'] } },
    [`return await commands.run('e', { m: ${JSON.stringify(literal)} });`]);
  assert.equal(value(result), literal);
});

test('commands decode text, JSON and nonempty lines', async () => {
  const results = await invoke({
    j: { run: "printf '{\"a\":1}'", output: 'json' },
    l: { run: "printf 'a\nb\n\nc\n'", output: 'lines' },
    x: 'echo hi',
  }, ['j', 'l', 'x'].map(name => `return await commands.run('${name}');`));
  assert.deepEqual(results.map(value), [{ a: 1 }, ['a', 'b', 'c'], 'hi']);
});

test('commands reject missing placeholders and undeclared names', async () => {
  const results = await invoke({ c: 'echo ${name}' },
    ["return await commands.run('c', {});", "return await commands.run('other');"]);
  assert.match(error(results[0]), /\$\{name\}/);
  assert.match(error(results[1]), /not in the commands allow-list/);
});

test('command errors keep messages past the engine format buffer', async () => {
  const tail = 'sashoush '.repeat(60) + 'end';
  const [result] = await invoke({ c: { run: ['sh', '-c', 'printf %s "$0" >&2; exit 3', '${m}'] } },
    [`return await commands.run('c', { m: ${JSON.stringify(tail)} });`]);
  const message = error(result);
  assert.match(message, /commands\.run: c: command failed \(exit 3\): sashoush/);
  assert.ok(message.endsWith(tail), message);
});

test('command timeouts terminate a blocked process within two seconds', async () => {
  const started = performance.now();
  const [result] = await invoke({ slow: { run: 'mkfifo hold; exec 3<> hold; read signal <&3', timeoutMs: 150 } },
    ["return await commands.run('slow');"]);
  assert.match(error(result), /timed out after 150ms/);
  assert.ok(performance.now() - started < 2000);
});

test('commands reject persistent specs in run and one-shot specs in start', async () => {
  const results = await invoke({ srv: { run: 'cat', persistent: true }, one: 'echo hi' },
    ["return await commands.run('srv');", "return await commands.start('one');"]);
  assert.match(error(results[0]), /persistent/);
  assert.match(error(results[1]), /not declared `persistent`/);
});

test('one-shot commands retain the leader result while cleaning up inherited output pipes', async () => {
  const [result] = await invoke({ c: { run: 'sleep 30 & printf sashoush; exit 7', timeoutMs: 2000 } },
    ["return await commands.exec('c');"]);
  assert.deepEqual(value(result), { exitCode: 7, success: false, stdout: 'sashoush', stderr: '' });
});

test('persistent commands retain output across calls and remove their record on stop', async () => {
  const status = "await commands.waitForOutput('s', 'up'); return commands.status('s');";
  const results = await invoke({ s: { run: 'echo up; mkfifo hold; exec 3<> hold; read signal <&3', persistent: true } },
    ["return await commands.start('s');", status, "await commands.stop('s'); return 'stopped';", status]);
  assert.ok(value(results[0]).pid > 0);
  assert.equal(value(results[1]).running, true);
  assert.match(value(results[1]).stdout, /up/);
  assert.equal(value(results[2]), 'stopped');
  assert.match(error(results[3]), /no persistent process/);
});
