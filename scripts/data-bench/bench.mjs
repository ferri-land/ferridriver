// Speed, processor time and memory of reading pages as Markdown, tool against tool, on
// this machine and in this run. BENCHMARKING.md says what may be claimed of it.
//
//   node bench.mjs [--runs 5] [--only one,many,big] [--json]
//
// FERRIDRIVER, LIGHTPANDA, BLOOD_BROWSER and CHROMIUM name the binaries.
import { spawn, execFile } from 'node:child_process';
import { existsSync, readdirSync } from 'node:fs';
import { createServer } from 'node:http';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';

import { article, assets } from './pages.mjs';

const option = (name, usual) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? usual : process.argv[at + 1];
};
const RUNS = Number(option('runs', 5));
const ONLY = option('only', 'one,medium,big,many').split(',');
const here = new URL('.', import.meta.url).pathname;
const cache = join(homedir(), process.platform === 'darwin' ? 'Library/Caches' : '.cache', 'ferridriver');
const installed = (prefix, ...rest) => {
  const found = existsSync(cache) ? readdirSync(cache).filter(name => name.startsWith(prefix)).sort().at(-1) : undefined;
  if (!found) return undefined;
  const inside = readdirSync(join(cache, found)).find(name => name.startsWith('chrome-headless')) ?? '';
  return join(cache, found, inside, ...rest);
};
const FERRIDRIVER = process.env.FERRIDRIVER ?? join(here, '../../target/release/ferridriver');
const LIGHTPANDA = process.env.LIGHTPANDA ?? installed('lightpanda-', 'lightpanda');
const BLOOD_BROWSER = process.env.BLOOD_BROWSER ?? installed('blood-browser-', 'blood-browser');
const CHROMIUM = process.env.CHROMIUM ?? installed('chromium-headless-shell-', 'chrome-headless-shell');

const at = 8;
const tools = {
  ferridriver: urls => [FERRIDRIVER, ['fetch', '--no-inherit', '--ignore-robots', '--per-host', String(at), '-j', String(at), ...urls]],
  'playwright + turndown': urls => ['node', [join(here, 'playwright.mjs'), CHROMIUM, String(at), ...urls]],
  ...(LIGHTPANDA && {
    lightpanda: urls => [LIGHTPANDA, ['fetch', '--dump', 'markdown', '--with-frames', '--load-resources', 'stylesheet', '--log-level', 'fatal', ...(urls.length > 1 ? ['--json'] : []), ...urls]],
  }),
  ...(BLOOD_BROWSER && { 'blood-browser': urls => [BLOOD_BROWSER, ['markdown', '-j', String(at), ...urls]] }),
};

const pages = new Map();
const server = createServer((request, response) => {
  const asset = assets[request.url];
  const [kind, body] = asset ?? ['text/html', pages.get(request.url.split('?')[0])];
  response.writeHead(body ? 200 : 404, { 'content-type': kind, 'cache-control': 'max-age=600' });
  response.end(body ?? 'not here');
});
await new Promise(resolve => server.listen(Number(option('port', 0)), '127.0.0.1', resolve));
const base = `http://127.0.0.1:${server.address().port}`;
pages.set('/one', article(20_000));
pages.set('/medium', article(500_000));
pages.set('/big', article(10_000_000));
for (let n = 0; n < 100; n++) pages.set(`/many/${n}`, article(20_000, `Article ${n}`));
const cases = {
  one: ['1 page of 20 KB, from nothing', [`${base}/one`]],
  medium: ['1 page of 500 KB', [`${base}/medium`]],
  big: ['1 page of 10 MB', [`${base}/big`]],
  many: ['100 pages of 20 KB', Array.from({ length: 100 }, (_, n) => `${base}/many/${n}`)],
};

const ps = promisify(execFile);
/** The memory and processor time of a process and all it started, helpers of a browser included. */
async function family(root) {
  const { stdout } = await ps('ps', ['-axo', 'pid=,ppid=,rss=,time=']);
  const rows = stdout.trim().split('\n').map(line => line.trim().split(/\s+/));
  const ids = new Set([String(root)]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const [pid, ppid] of rows) if (ids.has(ppid) && !ids.has(pid)) grew = !!ids.add(pid);
  }
  const seconds = time => time.split(/[:-]/).reduce((sum, part) => sum * 60 + Number(part), 0);
  return rows.filter(([pid]) => ids.has(pid)).map(([pid, , rss, time]) => ({ pid, rss: rss / 1024, cpu: seconds(time) }));
}

async function run([command, args]) {
  const started = performance.now();
  const child = spawn(command, args, { stdio: ['ignore', 'pipe', 'ignore'], env: { ...process.env, CLAUDECODE: '' } });
  let first, bytes = 0, peak = 0;
  const cpu = new Map();
  child.stdout.on('data', chunk => {
    first ??= performance.now() - started;
    bytes += chunk.length;
  });
  let over = false;
  const watching = (async () => {
    while (!over) {
      const members = await family(child.pid);
      peak = Math.max(peak, members.reduce((sum, { rss }) => sum + rss, 0));
      for (const { pid, cpu: spent } of members) cpu.set(pid, spent);
      await new Promise(resolve => setTimeout(resolve, 25));
    }
  })();
  const code = await new Promise(resolve => child.on('close', resolve));
  const wall = performance.now() - started;
  over = true;
  await watching;
  if (code !== 0) throw new Error(`${command} ended with ${code}`);
  return { wall, first: first ?? wall, bytes, peak, cpu: [...cpu.values()].reduce((sum, spent) => sum + spent, 0) * 1000 };
}

const median = values => values.toSorted((a, b) => a - b)[Math.floor(values.length / 2)];
const results = {};
for (const name of ONLY) {
  const [title, urls] = cases[name];
  // Turn by turn, so that whatever else the machine does falls on all of them.
  const measured = Object.fromEntries(Object.keys(tools).map(tool => [tool, []]));
  for (let turn = 0; turn < RUNS; turn++) {
    for (const [tool, command] of Object.entries(tools)) measured[tool].push(await run(command(urls)));
  }
  results[name] = Object.fromEntries(
    Object.entries(measured).map(([tool, all]) => [tool, Object.fromEntries(['wall', 'first', 'cpu', 'peak', 'bytes'].map(key => [key, Math.round(median(all.map(each => each[key])))]))]),
  );
  if (!process.argv.includes('--json')) {
    console.log(`\n${title}, median of ${RUNS}`);
    console.table(Object.fromEntries(Object.entries(results[name]).map(([tool, { wall, first, cpu, peak, bytes }]) => [tool, { 'all (ms)': wall, 'first output (ms)': first, 'processor (ms)': cpu, 'peak memory (MB)': peak, 'output (KB)': Math.round(bytes / 1024) }])));
  }
}
if (process.argv.includes('--json')) console.log(JSON.stringify(results, null, 2));
server.close();
