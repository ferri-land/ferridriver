// What people write by hand: Playwright, and turndown in the page.
import { readFileSync } from 'node:fs';
import { chromium } from 'playwright-core';

const [executablePath, at, ...urls] = process.argv.slice(2);
const source = name => readFileSync(new URL(`node_modules/${name}`, import.meta.url), 'utf8');
const library = `${source('turndown/dist/turndown.js')};${source('turndown-plugin-gfm/dist/turndown-plugin-gfm.js')}`;
const browser = await chromium.launch({ executablePath });
const context = await browser.newContext();
const waiting = [...urls];
await Promise.all(
  Array.from({ length: Math.min(Number(at), urls.length) }, async () => {
    const page = await context.newPage();
    for (let url = waiting.shift(); url; url = waiting.shift()) {
      await page.goto(url);
      await page.evaluate(library);
      const markdown = await page.evaluate(() => {
        const service = new TurndownService({ codeBlockStyle: 'fenced', headingStyle: 'atx' });
        service.use(turndownPluginGfm.gfm);
        service.remove(['script', 'style', 'noscript']);
        return service.turndown(document.body);
      });
      process.stdout.write(`${JSON.stringify({ url, markdown })}\n`);
    }
  }),
);
await browser.close();
