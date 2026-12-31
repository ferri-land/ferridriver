// How much of what the pages of tests/assets/corpus say each tool gets right.
//
//   bun score.ts [--missing]
import { execFile } from 'node:child_process';
import { readdirSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { extname, join } from 'node:path';
import { promisify } from 'node:util';

import { type Facts, mainContent, missing } from '../../tests/corpus/score';

const run = promisify(execFile);
const root = new URL('../../', import.meta.url).pathname;
const corpus = join(root, 'tests/assets/corpus');
const cache = join(homedir(), process.platform === 'darwin' ? 'Library/Caches' : '.cache', 'ferridriver');
const installed = (prefix: string, binary: string) => {
  const found = readdirSync(cache).filter(name => name.startsWith(prefix)).sort().at(-1);
  return found && join(cache, found, binary);
};
const FERRIDRIVER = process.env.FERRIDRIVER ?? join(root, 'target/release/ferridriver');
const LIGHTPANDA = process.env.LIGHTPANDA ?? installed('lightpanda-', 'lightpanda');
const BLOOD_BROWSER = process.env.BLOOD_BROWSER ?? installed('blood-browser-', 'blood-browser');

const tools: Record<string, (url: string, main: boolean) => [string, string[]]> = {
  ferridriver: (url, main) => [FERRIDRIVER, ['fetch', '--no-inherit', '--ignore-robots', ...(main ? ['--main'] : []), url]],
};
for (const browser of ['firefox', 'webkit'])
  tools[`ferridriver, ${browser}`] = (url, main) => [FERRIDRIVER, ['fetch', '--no-inherit', '--ignore-robots', '--browser', browser, ...(main ? ['--main'] : []), url]];
if (LIGHTPANDA)
  tools.lightpanda = (url, main) => [LIGHTPANDA, ['fetch', '--dump', 'markdown', '--with-frames', '--load-resources', 'stylesheet', '--load-resources', 'iframe', '--wait-until', 'networkidle', '--log-level', 'fatal', ...(main ? ['--strip-mode', 'clutter'] : []), url]];
if (BLOOD_BROWSER)
  tools['blood-browser'] = (url, main) => [BLOOD_BROWSER, ['markdown', ...(main ? ['--main-only'] : []), url]];

const TYPES: Record<string, string> = { '.html': 'text/html; charset=utf-8', '.json': 'application/json' };
const server = Bun.serve({
  port: 0,
  hostname: '127.0.0.1',
  async fetch(request) {
    const { pathname } = new URL(request.url);
    const file = Bun.file(join(root, 'tests/assets', pathname));
    return (await file.exists())
      ? new Response(file, { headers: { 'content-type': TYPES[extname(pathname)] ?? 'application/octet-stream' } })
      : new Response('not here', { status: 404 });
  },
});

const names = readdirSync(corpus).filter(name => name.endsWith('.facts.json')).map(name => name.replace('.facts.json', '')).sort();
const table: Record<string, Record<string, string>> = {};
for (const [tool, command] of Object.entries(tools)) {
  const row: Record<string, string> = {};
  const sum = { held: 0, facts: 0, kept: 0, keep: 0, dropped: 0, drop: 0 };
  for (const name of names) {
    const { facts, main }: Facts = JSON.parse(readFileSync(join(corpus, `${name}.facts.json`), 'utf8'));
    const read = async (onlyMain: boolean) => {
      const [binary, args] = command(`http://127.0.0.1:${server.port}/corpus/${name}.html`, onlyMain);
      const { stdout } = await run(binary, args, { env: { ...process.env, CLAUDECODE: '' }, maxBuffer: 1 << 26 });
      return stdout;
    };
    const lost = missing(await read(false), facts);
    if (process.argv.includes('--missing')) for (const fact of lost) console.log(tool, name, JSON.stringify(fact));
    row[name] = `${facts.length - lost.length}/${facts.length}`;
    sum.held += facts.length - lost.length;
    sum.facts += facts.length;
    if (main) {
      const { lost, noise } = mainContent(await read(true), main);
      sum.kept += main.keep.length - lost.length;
      sum.keep += main.keep.length;
      sum.dropped += main.drop.length - noise.length;
      sum.drop += main.drop.length;
    }
  }
  row['all facts'] = `${sum.held}/${sum.facts} (${((100 * sum.held) / sum.facts).toFixed(1)}%)`;
  row['main text kept'] = `${sum.kept}/${sum.keep}`;
  row['surroundings dropped'] = `${sum.dropped}/${sum.drop}`;
  table[tool] = row;
}
server.stop(true);
const rows = [...names, 'all facts', 'main text kept', 'surroundings dropped'];
console.table(Object.fromEntries(rows.map(row => [row, Object.fromEntries(Object.keys(table).map(tool => [tool, table[tool][row]]))])));
