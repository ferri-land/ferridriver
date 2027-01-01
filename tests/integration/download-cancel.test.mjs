import assert from 'node:assert/strict';
import { join } from 'node:path';
import { test } from '@ferridriver/test';
import { quote, workspace } from './support.mjs';

// Counts the endless downloads under way, which fall only when a browser closes its connection.
const SITE = `
let open = 0, begun = 0;
require('node:http').createServer((request, response) => {
  if (request.url === '/open') return response.end(JSON.stringify({ open, begun }));
  if (request.url !== '/endless') {
    response.writeHead(200, { 'content-type': 'text/html' });
    return response.end('<a id="here" href="/endless">here</a> <a id="tab" href="/endless" target="_blank">tab</a>');
  }
  open++; begun++;
  response.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': 'attachment; filename=endless.bin' });
  const timer = setInterval(() => response.write(Buffer.alloc(65536)), 20);
  response.on('close', () => { open--; clearInterval(timer); });
}).listen(0, '127.0.0.1', function () { console.log('port ' + this.address().port + ';'); });
`;

const until = async (what, answer) => {
  for (let tries = 0; tries < 100; tries++) {
    if (await answer()) return;
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  assert.fail(`never: ${what}`);
};

for (const [browserName, options] of [['headless shell', {}], ['Chromium', { channel: 'chromium' }]]) {
  for (const transport of ['pipe', 'ws']) {
    test(`${browserName} over ${transport} stops a download that is cancelled, also once its tab has closed`, async () => {
      const root = await workspace({ 'site.cjs': SITE });
      await commands.start('stdio', { command: `exec node ${quote(join(root, 'site.cjs'))}` });
      const browser = await chromium({ transport }).launch({ headless: true, ...options });
      try {
        const [, port] = (await commands.waitForOutput('stdio', ';')).match(/port (\d+);/);
        const site = `http://127.0.0.1:${port}`;
        const context = await browser.newContext();
        const page = await context.newPage();
        const probe = await context.newPage();
        await page.goto(site);
        await probe.goto(site);
        const counted = () => probe.evaluate(async () => (await fetch('/open')).json());

        for (const [link, begun] of [['#here', 1], ['#tab', 2]]) {
          const started = page.waitForEvent('download');
          const popup = link === '#tab' ? page.waitForEvent('popup') : undefined;
          await page.click(link, { noWaitAfter: true });
          const download = await started;
          await until('the download runs', async () => (await counted()).open === 1);
          const tab = await popup;
          if (tab && options.channel) await until('the tab closes', () => tab.isClosed());
          await download.cancel();
          assert.match(await download.failure(), /cancel/, link);
          await until('the browser lets go of the download', async () => (await counted()).open === 0);
          assert.deepEqual(await counted(), { open: 0, begun });
        }
        await until('no tab is left over', () => context.pages().length === 2);
      } finally {
        await browser.close();
        await commands.stop('stdio');
      }
    });
  }
}
