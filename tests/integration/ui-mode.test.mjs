import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { expect, test } from '@ferridriver/test';
import { fixtureServer, workspace } from './support.mjs';
import { testServer, uiServer } from './ui-support.mjs';

const config = `[test]
  testDir = "specs"
  testMatch = ["**/*.spec.ts"]
  workers = 1
  reporter = []
  [test.browser]
  headless = true
`;
const args = ['test', '--ui', '--ui-port', '0', '--headless', '--no-inherit', '-c', 'ferridriver.toml'];

const summary = page => page.locator('.progress-text');
const row = (page, title) => page.getByRole('treeitem').filter({ hasText: title });
const runAll = async page => {
  await page.getByRole('button', { name: 'Run all' }).click();
  await expect(page.getByRole('button', { name: 'Run all' })).toBeEnabled({ timeout: 20000 });
};

test('the app keeps every result over a second run and a reload', async ({ page }) => {
  const cwd = await workspace({
    'ferridriver.toml': config,
    'specs/a.spec.ts': `import { test, expect } from '@ferridriver/test';
      test('passes', () => {});
      test.skip('is skipped', () => {});
      test('fails', () => { expect(1).toBe(2); });`,
  });
  await uiServer(cwd, args, async url => {
    await page.goto(url);
    await expect(page.getByRole('treeitem')).toHaveCount(4);
    for (let run = 0; run < 2; run++) {
      await runAll(page);
      await expect(summary(page)).toHaveText('1 failed1 passed1 skipped');
      await expect(row(page, 'a.spec.ts').locator('.total')).toHaveText('1/3');
    }
    await page.reload();
    await expect(summary(page)).toHaveText('1 failed1 passed1 skipped');
    await page.getByRole('button', { name: 'How to run' }).click();
    await page.getByLabel('Theme').selectOption('Dark');
    await page.keyboard.press('Escape');
    await row(page, 'fails').click();
    await expect(page.frameLocator('iframe.trace').locator('html')).toHaveClass(/dark-mode/);
    await expect(page.frameLocator('iframe.trace').getByText('Actions')).toBeVisible();
    await page.getByRole('tab', { name: 'Errors' }).click();
    await expect(page.getByRole('tabpanel')).toContainText(/Expected: 2\s+Received: 1/);

    await page.getByRole('searchbox').fill('passes');
    await expect(page.getByRole('treeitem')).toHaveCount(2);
    await page.getByRole('searchbox').fill('');
    await page.getByRole('button', { name: 'Failed 1' }).click();
    await expect(page.getByRole('treeitem')).toHaveCount(2);
  });
});

test('what a test prints shows while it runs', async ({ page, request }) => {
  await fixtureServer(async base => {
    const cwd = await workspace({
      'ferridriver.toml': config,
      'specs/a.spec.ts': `import { test } from '@ferridriver/test';
        test('waits', async ({ page }) => {
          console.log('said before the wait');
          await page.goto(${JSON.stringify(base + '/fx/control/page/ui-output')});
        });`,
    });
    await uiServer(cwd, args, async url => {
      await page.goto(url);
      await row(page, 'waits').click();
      await page.keyboard.press('Enter');
      await request.get(base + '/fx/control/held/ui-output');
      await page.getByRole('tab', { name: 'Output' }).click();
      await expect(page.getByRole('tabpanel')).toContainText('said before the wait');
      await expect(page.getByRole('button', { name: 'Stop', exact: true })).toBeVisible();
      await request.get(base + '/fx/control/release/ui-output');
      await expect(summary(page)).toHaveText('1 passed');
    });
  });
});

test('a changed screenshot is accepted by a click', async ({ page }) => {
  const spec = size => `import { test, expect } from '@ferridriver/test';
    test('looks right', async ({ page }) => {
      await page.setContent('<div style="width:${size}px;height:50px;background:teal"></div>');
      await expect(page).toHaveScreenshot('box.png');
    });`;
  const cwd = await workspace({ 'ferridriver.toml': config, 'specs/a.spec.ts': spec(80) });
  await uiServer(cwd, args, async url => {
    await page.goto(url);
    await row(page, 'looks right').click();
    await testServer(url, async ui => {
      await ui.call('runTests', { updateSnapshots: 'all' });
    });
    const changed = spec(120);
    await commands.run('probe', { command: `cat > '${join(cwd, 'specs/a.spec.ts')}' <<'END'\n${changed}\nEND` });
    await runAll(page);
    await expect(summary(page)).toHaveText('1 failed');
    await page.getByRole('tab', { name: 'Snapshots' }).click();
    await expect(page.getByRole('tabpanel').locator('canvas')).toBeVisible();
    await page.getByRole('button', { name: 'Accept' }).click();
    await expect(summary(page)).toHaveText('1 passed');
  });
});

test('a test server takes only files of the project as a baseline', async () => {
  const cwd = await workspace({ 'ferridriver.toml': config, 'specs/a.spec.ts': '', 'mine.png': 'x' });
  await uiServer(cwd, args, async url => {
    await testServer(url, async ui => {
      for (const [actual, snapshot] of [
        ['/etc/hosts', join(cwd, 'specs/a.png')],
        [join(cwd, 'mine.png'), '/tmp/ferridriver-escaped.png'],
        [join(cwd, 'mine.png'), `${cwd}/../escaped.png`],
      ]) {
        const id = await ui.send('acceptSnapshot', { actual, snapshot });
        let answer;
        do answer = await ui.next(); while (answer.id !== id);
        assert.match(answer.error, /is not of this project/);
      }
      await ui.call('acceptSnapshot', { actual: join(cwd, 'mine.png'), snapshot: join(cwd, 'specs/new/a.png') });
      assert.equal(await readFile(join(cwd, 'specs/new/a.png'), 'utf8'), 'x');
    });
  });
});

test('a test is gone through call by call, and run several times', async ({ page }) => {
  const cwd = await workspace({
    'ferridriver.toml': config,
    'specs/a.spec.ts': `import { test, expect } from '@ferridriver/test';
      test('clicks', async ({ page }) => {
        await page.setContent('<button>go</button>');
        await page.locator('button').click();
      });`,
  });
  await uiServer(cwd, args, async url => {
    await page.goto(url);
    await row(page, 'clicks').click();
    await page.getByRole('button', { name: 'How to run' }).click();
    await page.getByLabel('Pause at each call').check();
    await page.keyboard.press('Escape');
    await page.locator('main').getByRole('button', { name: 'Run', exact: true }).click();
    const bar = page.locator('.paused');
    await expect(bar).toContainText('Before page.setContent');
    await expect(bar).toContainText('a.spec.ts:3');
    await page.keyboard.press('F10');
    await expect(bar).toContainText('Before locator.click');
    await bar.getByRole('button', { name: 'Resume' }).click();
    await expect(bar).toBeHidden();
    await expect(summary(page)).toHaveText('1 passed');

    await page.getByRole('button', { name: 'How to run' }).click();
    await page.getByLabel('Pause at each call').uncheck();
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: '×10' }).click();
    await expect(page.getByRole('group', { name: '10 results' }).getByRole('button')).toHaveCount(10);
    await expect(summary(page)).toHaveText('1 passed');
  });
});

test('a watched scenario runs again when its steps change', async ({ page }) => {
  const steps = heading => `Then('the heading is right', async ({ page }) => {
    await page.setContent('<h1>${heading}</h1>');
    await expect(page.locator('h1')).toHaveText('right', { timeout: 300 });
  });`;
  const cwd = await workspace({
    'features/a.feature': 'Feature: Heading\n  Scenario: it is there\n    Then the heading is right\n',
    'steps/s.js': steps('wrong'),
  });
  const bdd = ['bdd', '--ui', '--ui-port', '0', '--headless', '--no-inherit', '--steps', 'steps/*.js', 'features/*.feature'];
  await uiServer(cwd, bdd, async url => {
    await page.goto(url);
    await row(page, 'it is there').click();
    await runAll(page);
    await expect(summary(page)).toHaveText('1 failed');
    await page.getByRole('tab', { name: 'Feature' }).click();
    const line = page.locator('.feature li').filter({ hasText: 'Then the heading is right' });
    await expect(line).toHaveClass(/failed/);
    await expect(line).toContainText('Expected: "right"');

    await page.keyboard.press('w');
    await commands.run('probe', { command: `cat > '${join(cwd, 'steps/s.js')}' <<'END'\n${steps('right')}\nEND` });
    await expect(summary(page)).toHaveText('1 passed', { timeout: 10000 });
    await expect(line).toHaveClass(/passed/);
  });
});
