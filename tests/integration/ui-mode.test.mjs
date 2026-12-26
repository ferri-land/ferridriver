import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { expect, test } from '@ferridriver/test';
import { fixtureServer, passed, run, workspace } from './support.mjs';
import { testServer, uiServer } from './ui-support.mjs';

const config = `[test]
  testDir = "specs"
  testMatch = ["**/*.spec.ts"]
  workers = 1
  reporter = []
  [test.use]
  headless = true
`;
const args = ['test', '--ui', '--ui-port', '0', '--headless', '--no-inherit', '-c', 'ferridriver.toml'];

const summary = page => page.getByRole('group', { name: 'Filters' });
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
      await expect(summary(page)).toHaveText('Failed 1Passed 1Skipped 1');
      await expect(row(page, 'a.spec.ts').locator('.total')).toHaveText('1 failed');
    }
    await page.reload();
    await expect(summary(page)).toHaveText('Failed 1Passed 1Skipped 1');
    await page.getByRole('button', { name: 'Options' }).click();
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
      await expect(summary(page)).toHaveText('Passed 1');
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
    await expect(summary(page)).toHaveText('Failed 1');
    await page.getByRole('tab', { name: 'Snapshots' }).click();
    await expect(page.getByRole('tabpanel').locator('canvas')).toBeVisible();
    await page.getByRole('button', { name: 'Accept' }).click();
    await expect(summary(page)).toHaveText('Passed 1');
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
    await page.getByRole('button', { name: 'Options' }).click();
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
    await expect(summary(page)).toHaveText('Passed 1');

    await page.getByRole('button', { name: 'Options' }).click();
    await page.getByLabel('Pause at each call').uncheck();
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: '×10' }).click();
    await expect(page.getByRole('group', { name: '10 results' }).getByRole('button')).toHaveCount(10);
    await expect(summary(page)).toHaveText('Passed 1');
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
  const bdd = ['test', '--ui', '--ui-port', '0', '--headless', '--no-inherit', '--steps', 'steps/*.js', 'features/*.feature'];
  await uiServer(cwd, bdd, async url => {
    await page.goto(url);
    await row(page, 'it is there').click();
    await runAll(page);
    await expect(summary(page)).toHaveText('Failed 1');
    await page.getByRole('tab', { name: 'Feature' }).click();
    const line = page.locator('.feature li').filter({ hasText: 'Then the heading is right' });
    await expect(line).toHaveClass(/failed/);
    await expect(line).toContainText('Expected: "right"');

    await page.keyboard.press('w');
    await commands.run('probe', { command: `cat > '${join(cwd, 'steps/s.js')}' <<'END'\n${steps('right')}\nEND` });
    await expect(summary(page)).toHaveText('Passed 1', { timeout: 10000 });
    await expect(line).toHaveClass(/passed/);
  });
});

const slowImport = {
  'node_modules/slow-kit/package.json': '{"name":"slow-kit","type":"module","main":"index.js"}',
  'node_modules/slow-kit/index.js': 'const end = performance.now() + 60; while (performance.now() < end) {} export const kit = 1;',
  'specs/kit.ts': `export { kit } from 'slow-kit';`,
  'specs/slow.spec.ts': `import { test, expect } from '@ferridriver/test';
    import { kit } from './kit';
    test('has a kit', () => { expect(kit).toBe(1); });`,
  'specs/quick.spec.ts': `import { test } from '@ferridriver/test'; test('has none', () => {});`,
};

async function seesTheSlowImport(page) {
  await page.getByRole('button', { name: 'Imports' }).click();
  const rows = page.locator('.speed > li');
  await expect(rows.first()).toContainText('specs/slow.spec.ts');
  await rows.first().locator('summary').click();
  await expect(rows.first().locator('details > .load').first()).toContainText('slow-kit');
  await page.getByRole('button', { name: 'Packages' }).click();
  await expect(rows).toHaveCount(1);
  await expect(rows.first()).toContainText('slow-kit');
  await page.getByRole('button', { name: 'Modules' }).click();
  await expect(rows.first()).toContainText('node_modules/slow-kit/index.js');
  await expect(rows.first()).toContainText('from specs/kit.ts');
  await expect(rows.first().locator('.phases')).toHaveAttribute('aria-label', /Run (6|7|8|9|\d\d)\dms/);
}

test('the app shows which import is slow, whichever tests ran last', async ({ page }) => {
  const cwd = await workspace({ 'ferridriver.toml': config, ...slowImport });
  await uiServer(cwd, args, async url => {
    await page.goto(url);
    await row(page, 'has none').click();
    await page.keyboard.press('Enter');
    await expect(summary(page)).toContainText('Passed 1');
    await seesTheSlowImport(page);
  });
});

test('the HTML report shows which import is slow', async ({ page }) => {
  const cwd = await workspace({ 'ferridriver.toml': config, ...slowImport });
  const result = await run(['test', '--no-inherit', '-c', 'ferridriver.toml', '--reporter', 'html=out/report.html'], { cwd });
  passed(result);
  await page.goto(`file://${join(cwd, 'out/report.html')}`);
  await seesTheSlowImport(page);
});

test('a test is one row over its projects, and a worker keeps its row in the timeline', async ({ page }) => {
  const projects = ['wide', 'narrow'].map(name => `[[test.projects]]\nname = "${name}"\n`).join('');
  const cwd = await workspace({
    'ferridriver.toml': config + projects,
    'specs/a.spec.ts': `import { test, expect } from '@ferridriver/test';
      test('fails in one', async ({ page }, info) => {
        await page.setContent('<h1>x</h1>');
        await expect(page.locator('h1')).toHaveText(info.project.name === 'narrow' ? 'y' : 'x', { timeout: 100 });
      });
      test('passes in both', () => {});`,
  });
  await uiServer(cwd, args, async url => {
    await page.goto(url);
    await runAll(page);
    await expect(summary(page)).toHaveText('Failed 1Passed 3');
    await expect(page.getByRole('treeitem')).toHaveCount(3);
    await expect(row(page, 'fails in one').locator('.project')).toHaveText('narrow');
    await expect(row(page, 'passes in both').locator('.project')).toHaveCount(0);

    const variant = page.getByRole('group', { name: 'Project', exact: true });
    await expect(page.getByRole('heading', { name: 'fails in one' })).toBeVisible();
    await expect(variant.getByRole('button', { name: 'narrow' })).toHaveAttribute('aria-pressed', 'true');
    const viewer = page.frameLocator('iframe.trace');
    await expect(viewer.getByText('expect.toHaveText').first()).toBeVisible();
    await expect(viewer.getByText('page.screenshot')).toHaveCount(0);
    await expect(viewer.getByRole('tab', { name: 'Errors' })).toBeHidden();
    await variant.getByRole('button', { name: 'wide' }).click();
    await expect(page.getByRole('tab', { name: 'Errors' })).toHaveCount(0);

    await page.getByRole('button', { name: 'Timeline' }).click();
    await expect(page.locator('.lane')).toHaveCount(1);
  });
});

test('a trace has each assertion and each call once, and opens on what failed', async ({ page }) => {
  const cwd = await workspace({
    'ferridriver.toml': config,
    'specs/a.spec.ts': `import { test, expect } from '@ferridriver/test';
      test('asserts', async ({ page }) => {
        await page.setContent('<p>x</p>');
        await expect(page.locator('p')).toHaveText('x');
        expect('q').not.toBe('q');
      });`,
  });
  await uiServer(cwd, args, async url => {
    await page.goto(url);
    await runAll(page);
    const actions = page.frameLocator('iframe.trace').getByTestId('actions-tree').getByRole('treeitem');
    await expect(actions.filter({ hasText: 'not toBe' })).toHaveAttribute('aria-selected', 'true');
    await expect(actions).toHaveText([/page.setContent/, /expect.toHaveText/, /Expect "not toBe"/, /attach/]);
    await page.getByRole('tab', { name: 'Errors' }).click();
    await expect(page.locator('.expected')).toHaveText("Expected: not 'q'");
  });
});
