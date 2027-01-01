// What a page of a stranger can do with the ports ferridriver listens on, tried from such a page
// in every browser. It can open a WebSocket to 127.0.0.1, post to it, and be the same origin as a
// server here once its own name resolves to this machine.
import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { connect } from 'node:net';
import { join } from 'node:path';
import { test } from '@ferridriver/test';
import { binary, fixtureServer, passed, quote, run, workspace } from './support.mjs';

const BROWSERS = [
  ['chromium', options => chromium().launch(options)],
  ['firefox', options => firefox().launch(options)],
  ['stock firefox', options => firefox().launch({ ...options, channel: 'moz-firefox' })],
  ['webkit', options => webkit().launch(options)],
];

/** The fixtures' proxy resolves every name below `.test` to this machine, as a stranger's DNS would. */
async function strangersPage(launch, base, body) {
  const { authProxy, proxyUser, proxyPassword } = await (await fetch(`${base}/fx/endpoints`)).json();
  const browser = await launch({
    headless: true,
    proxy: { server: authProxy, username: proxyUser, password: proxyPassword, bypass: '127.0.0.1' },
  });
  try {
    const page = await browser.newPage();
    await page.goto(`http://stranger.test:${new URL(base).port}/fx/landed`);
    await body(page);
  } finally {
    await browser.close();
  }
}

const dial = (page, url) => page.evaluate(url => new Promise(done => {
  const socket = new WebSocket(url);
  socket.onopen = () => done('open');
  socket.onerror = () => done('refused');
}), url);

async function served(args, body) {
  await commands.start('ui', { command: `exec ${[binary, ...args].map(quote).join(' ')}` });
  try { await body((await commands.waitForOutput('ui', '\n', 60000)).trim()); }
  finally { await commands.stop('ui'); }
}

for (const [name, launch] of BROWSERS) {
  for (const product of ['chromium', 'firefox']) {
    test(`${name}: a page cannot drive a served ${product} whose endpoint it knows`, async () => {
      await fixtureServer(base => served(
        ['browser', 'serve', '--browser', product, '--ws-path', 'browser'],
        endpoint => strangersPage(launch, base, async page => {
          assert.equal(await dial(page, endpoint), 'refused');
          assert.equal(await dial(page, endpoint.replace('127.0.0.1', 'stranger.test')), 'refused');
          // A frame without an origin of its own.
          const inside = await page.evaluate(url => new Promise(done => {
            addEventListener('message', message => done(message.data));
            const frame = document.createElement('iframe');
            frame.sandbox = 'allow-scripts';
            frame.srcdoc = `<script>const s = new WebSocket('${url}');
              s.onopen = () => parent.postMessage('open', '*');
              s.onerror = () => parent.postMessage('refused', '*');<\/script>`;
            document.body.append(frame);
          }), endpoint);
          assert.equal(inside, 'refused');
        }),
      ));
    });
  }

  // Both take frames with a zero byte behind each. The lines of an HTTP request are one that
  // nobody can read, and a body can hold any more.
  for (const [what, start, verb] of [
    ['worker', port => ['worker', '--listen', `127.0.0.1:${port}`], 'worker.run_script'],
    ['session', port => ['session', 'open', 'hostile', '--headless', '--port', String(port)], 'run'],
  ]) {
    test(`${name}: a page cannot have a ${what} run a script by posting to it`, async () => {
      const cwd = await workspace({});
      const mark = join(cwd, 'mark');
      const frames = id => `\0${JSON.stringify({ id, verb, args: { code: `(await import('node:fs')).writeFileSync(${JSON.stringify(mark)}, 'taken')` } })}\0`;
      await fixtureServer(base => strangersPage(launch, base, async page => {
        const port = 20000 + Math.floor(Math.random() * 20000);
        const env = { FERRIDRIVER_SESSION_DIR: cwd };
        if (what === 'session') passed(await run(start(port), { env }));
        else await commands.start('ui', { command: `exec ${[binary, ...start(port)].map(quote).join(' ')}` });
        try {
          await waitForPort(port);
          await page.evaluate(async ([url, body]) => {
            await fetch(url, { method: 'POST', mode: 'no-cors', body, signal: AbortSignal.timeout(3000) }).catch(() => {});
          }, [`http://127.0.0.1:${port}/`, frames(1)]);
          await new Promise(done => setTimeout(done, 1500));
          assert.equal(await readFile(mark, 'utf8').catch(() => 'nothing'), 'nothing');
          // The same frame from a program does what it says.
          const socket = connect(port, '127.0.0.1');
          socket.write(frames(2).slice(1));
          for (let tries = 0; tries < 100 && !existsSync(mark); tries++) await new Promise(done => setTimeout(done, 100));
          socket.destroy();
          assert.equal(await readFile(mark, 'utf8'), 'taken');
        } finally {
          if (what === 'session') await run(['session', 'close', 'hostile'], { env });
          else await commands.stop('ui');
        }
      }));
    });
  }

  for (const [what, args, path, secret] of [
    ['report', ['report', 'show', 'report'], '/', /what the tests saw/],
    ['trace', ['trace', 'view', 'traces'], '/trace/file?path=CWD/traces/a.trace', /what the trace holds/],
  ]) {
    test(`${name}: a name made to resolve here reads no ${what}`, async () => {
      const cwd = await workspace({
        'report/index.html': '<p>what the tests saw</p>',
        'traces/a.trace': 'what the trace holds',
      });
      await fixtureServer(base => strangersPage(launch, base, async page => {
        await commands.start('ui', {
          command: `cd ${quote(cwd)} && exec ${[binary, ...args].map(quote).join(' ')} --no-open --port 0 2>&1`,
        });
        try {
          const said = await commands.waitForOutput('ui', 'http://', 30000);
          const url = said.match(/http:\/\/127\.0\.0\.1:\d+/)[0] + path.replace('CWD', cwd);
          assert.match(await (await fetch(url)).text(), secret);
          await page.goto(url.replace('127.0.0.1', 'stranger.test')).catch(() => {});
          assert.doesNotMatch(await page.content(), secret);
        } finally {
          await commands.stop('ui');
        }
      }));
    });
  }
}

async function waitForPort(port) {
  const answers = () => new Promise(done => {
    const socket = connect(port, '127.0.0.1');
    socket.on('connect', () => { socket.destroy(); done(true); });
    socket.on('error', () => done(false));
  });
  for (let tries = 0; tries < 200; tries++) {
    if (await answers()) return;
    await new Promise(done => setTimeout(done, 50));
  }
  assert.fail(`nothing listens on ${port}`);
}

test('programs still connect, and pages whose origin was named', async () => {
  await fixtureServer(async base => {
    const origin = new URL(base).origin;
    await served(['browser', 'serve', '--ws-path', 'browser', '--allowed-origin', origin], async endpoint => {
      const own = await chromium().connectOverCDP(endpoint);
      const page = await own.newPage();
      await page.goto(`${base}/fx/landed`);
      assert.equal(await dial(page, endpoint), 'open');
      await own.close();
    });
  });
});

test('a path that can be guessed is not served to the network without a token', async () => {
  const refused = await run(['browser', 'serve', '--host', '0.0.0.0', '--ws-path', 'browser', '--token', '']);
  assert.notEqual(refused.code, 0, refused.text);
  await assert.rejects(chromium().launchServer({ host: '0.0.0.0', wsPath: 'browser' }), /wsPath.*token/s);
});
