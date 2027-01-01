import assert from 'node:assert/strict';
import { join } from 'node:path';
import { test } from '@ferridriver/test';
import { binary, passed, quote, repo, run, workspace } from './support.mjs';

// A driver that knows only what W3C has, as the ones of Safari and of phones do.
for (const bidi of [false, true]) {
  test(`pages are read through a WebDriver, bidi=${bidi}`, async () => {
    test.slow();
    let driver = process.env.FERRIDRIVER_CHROMEDRIVER;
    if (!driver) {
      const installed = await commands.exec('probe', { command: `${quote(binary)} install chromedriver --no-remove --format json` });
      assert.equal(installed.exitCode, 0, installed.stdout + installed.stderr);
      driver = JSON.parse(installed.stdout).find(entry => entry.browser === 'chromedriver').path;
    }
    const chrome = {
      binary: process.env.FERRIDRIVER_WEBDRIVER_CHROME ?? chromium().executablePath(),
      args: ['--headless=new', '--no-sandbox', '--no-first-run', '--password-store=basic', '--use-mock-keychain'],
    };
    await commands.start('chromedriver', { command: `${quote(driver)} --port=0` });
    await commands.start('static', { binary: join(repo, 'target/debug/ferridriver-fixtures'), dir: join(repo, 'tests/assets') });
    try {
      const base = (await commands.waitForOutput('static', '\n')).match(/serving (http:\/\/127\.0\.0\.1:\d+)/)[1];
      let output = await commands.waitForOutput('chromedriver', 'started successfully on port');
      if (!/on port \d+/.test(output)) output = await commands.waitForOutput('chromedriver', '\n');
      const port = output.match(/started successfully on port (\d+)/)[1];
      const cwd = await workspace({ 'main.ts': `
        import assert from 'node:assert/strict';
        import { factsOf, open, PAGES } from ${JSON.stringify(join(repo, 'tests/corpus/pages.ts'))};
        import { missing } from ${JSON.stringify(join(repo, 'tests/corpus/score.ts'))};
        const browser = await chromium().connect('http://127.0.0.1:${port}', {
          capabilities: { webSocketUrl: ${bidi}, 'goog:chromeOptions': ${JSON.stringify(chrome)} },
        });
        try {
          const page = browser.contexts()[0].pages()[0];
          for (const name of PAGES) {
            await open(page, name, ${JSON.stringify(base)});
            assert.deepEqual(missing(await page.markdown(), factsOf(name).facts), [], name);
          }
          await open(page, 'shop', ${JSON.stringify(base)});
          assert.deepEqual(await page.extract(['.card h3']), ['Steel kettle 1.7 l', 'Glass kettle 1 l', 'Travel kettle']);
          assert.equal(await page.locator('h1').markdown(), '# Kettles');
          assert.equal((await page.extractStructured({ include: ['forms'] })).forms[0].fields[0].name, 'q');
          const ready = page.waitForFunction(() => (globalThis as any).isReady, null, { timeout: 5000 });
          await new Promise(resolve => setTimeout(resolve, 300));
          await page.evaluate(() => { (globalThis as any).isReady = true; });
          await ready;
        } finally { await browser.close(); }
        export default 'read';
      ` });
      const result = await run(['run', '--no-inherit', '--json', join(cwd, 'main.ts')]);
      passed(result);
      assert.equal(JSON.parse(result.stdout).value, 'read', result.text);
    } finally {
      await commands.stop('chromedriver');
      await commands.stop('static');
    }
  });
}
