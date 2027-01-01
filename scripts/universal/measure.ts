// One round of numbers for one browser, run by `baseline.py` through `ferridriver run`.
//
//   ferridriver run measure.ts -- '{"name":"chromium","transport":"ws","pages":[1,10,50]}'
//
// Times are in milliseconds, memory in MB. Memory is asked of the system for the browser's own
// processes: those that descend from this one, and on macOS those WebKit has started for it by launchd,
// which are told by the executable's directory and by having started after this did.
import { execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';

const asked = args[0] as unknown as string;
const { name, transport, channel, connect, pages: counts = [], calls = 300 } = JSON.parse(asked);

const body = (n: number) =>
  `<!doctype html><title>page ${n}</title><h1 id=h>Page ${n}</h1><input id=i>` +
  Array.from({ length: 40 }, (_, at) => `<p class=p>Paragraph ${at} of page ${n}, with <a href="/${at}">a link</a>.</p>`).join('');
const server = createServer((request, response) => {
  response.writeHead(200, { 'content-type': 'text/html' });
  response.end(body(Number(request.url?.slice(1)) || 0));
});
await new Promise<void>(resolve => server.listen(0, '127.0.0.1', () => resolve()));
const base = `http://127.0.0.1:${(server.address() as { port: number }).port}`;

const mac = process.platform === 'darwin';
type Row = { pid: number; parent: number; rss: number; command: string };
const table = (): Row[] =>
  execFileSync('ps', ['-axo', 'pid=,ppid=,rss=,comm='], { maxBuffer: 1 << 24 }).toString().split('\n').filter(Boolean).map(line => {
    const [, pid, parent, rss, command] = /^\s*(\d+)\s+(\d+)\s+(\d+)\s+(.*)$/.exec(line)!;
    return { pid: +pid, parent: +parent, rss: +rss / 1024, command };
  });
const before = new Set(table().map(row => row.pid));
const family = () => {
  const rows = table();
  const mine = new Set([process.pid]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const row of rows) if (mine.has(row.parent) && !mine.has(row.pid)) grew = !!mine.add(row.pid);
  }
  return rows.filter(
    row => row.pid !== process.pid && !before.has(row.pid) && !/(^|\/)(ps|footprint)$/.test(row.command) &&
      (mine.has(row.pid) || (name === 'webkit' && row.parent === 1 && row.command.includes('/webkit'))),
  );
};
/** Memory the system would get back: the physical footprint on macOS, the proportional set on Linux. */
const memory = () => {
  const rows = family();
  if (!rows.length) return null;
  const rss = rows.reduce((sum, row) => sum + row.rss, 0);
  let owned = 0;
  if (mac) {
    const told = execFileSync('/usr/bin/footprint', ['--noCategories', '-f', 'bytes', ...rows.map(row => String(row.pid))], { maxBuffer: 1 << 24 }).toString();
    for (const [, bytes] of told.matchAll(/Footprint: (\d+) B/g)) owned += Number(bytes) / 2 ** 20;
  } else {
    for (const { pid } of rows) {
      try {
        const kb = /^Pss:\s+(\d+)/m.exec(readFileSync(`/proc/${pid}/smaps_rollup`, 'utf8'));
        owned += Number(kb?.[1] ?? 0) / 1024;
      } catch (error) {
        // One that ended since `ps` listed it, such as the renderer of a page just closed.
        if (table().some(row => row.pid === pid && !row.command.includes('<defunct>'))) throw error;
      }
    }
  }
  return { owned, rss, processes: rows.length };
};

const types: Record<string, any> = { chromium, firefox, webkit, ladybird, lightpanda, 'blood-browser': bloodBrowser };
const time = async (work: () => Promise<unknown>) => {
  const started = performance.now();
  await work();
  return performance.now() - started;
};
/** The middle of `times` calls, which a pause of the machine does not move. */
const middle = async (times: number, work: (n: number) => Promise<unknown>) => {
  const took: number[] = [];
  for (let n = 0; n < times; n++) took.push(await time(() => work(n)));
  return took.sort((a, b) => a - b)[times >> 1];
};

const numbers: Record<string, number | null> = {};
const failed: Record<string, string> = {};
const attempt = async (what: string, work: () => Promise<number>) => {
  try {
    numbers[what] = await work();
  } catch (error) {
    numbers[what] = null;
    failed[what] = String((error as Error).message).split('\n')[0];
  }
};

const type = name === 'chromium' && transport ? chromium({ transport }) : (types[name] ?? types.chromium)();
const started = performance.now();
const browser = connect ? await type.connect(connect) : await type.launch({ headless: true, channel });
numbers['launch'] = performance.now() - started;
// A page in a context of its own, or in the only one of a browser that has no more.
let page: Awaited<ReturnType<typeof browser.newPage>>;
let newPage = () => browser.newPage();
try {
  page = await newPage();
} catch (error) {
  if (!/isolated contexts|has no contexts/.test(String(error))) throw error;
  newPage = () => browser.contexts()[0].newPage();
  page = await newPage();
}
await page.goto(`${base}/1`);
numbers['first page'] = performance.now() - started;

// Not counted: caches fill and code warms up.
for (let n = 0; n < 50; n++) await page.evaluate('1');
await attempt('evaluate', () => middle(calls, () => page.evaluate('1')));
await attempt('textContent', () => middle(calls, () => page.locator('#h').textContent()));
await attempt('fill', () => middle(calls >> 1, n => page.locator('#i').fill(String(n))));
await attempt('goto', () => middle(30, n => page.goto(`${base}/${n}`)));
await attempt('goto, routed', async () => {
  await page.route('**/*', route => route.fulfill({ contentType: 'text/html', body: body(0) }));
  const took = await middle(30, n => page.goto(`${base}/${n}`));
  await page.unrouteAll();
  return took;
});
await attempt('new page', () => middle(10, async () => (await newPage()).close()));

const memories: Record<string, ReturnType<typeof memory>> = {};
const open = [page];
for (const count of counts as number[]) {
  try {
    while (open.length < count) {
      const next = await newPage();
      await next.goto(`${base}/${open.length}`);
      open.push(next);
    }
    await new Promise(resolve => setTimeout(resolve, 500));
    memories[count] = memory();
  } catch (error) {
    memories[count] = null;
    failed[`memory at ${count}`] = String((error as Error).message).split('\n')[0];
  }
}
const version = browser.version();
await browser.close();
server.close();
export default { name, version, numbers, memories, failed };
