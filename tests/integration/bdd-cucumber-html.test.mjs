import assert from 'node:assert/strict';
import { readFile, readdir } from 'node:fs/promises';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { test } from '@ferridriver/test';
import { run, workspace } from './support.mjs';

const suite = (options = '') => workspace({
  'ferridriver.toml': `[test.use]
screenshot = "off"
[[test.reporter]]
name = "cucumber-html"
outputFile = "out/index.html"
${options}
[[test.projects]]
name = "one"
[[test.projects]]
name = "two"
`,
  'features/cart.feature': `Feature: Cart
  Scenario: Two items
    Given 2 items of 5 euro
    Then the total is 10

  Scenario: One </script> item
    Given 1 items of 5 euro
    Then the total is 6

  Scenario: Paying
    When they pay
`,
  'steps/steps.js': `import { After, Given, Then } from '@cucumber/cucumber';
Given('{int} items of {int} euro', function (count, price) { this.total = count * price; });
Then('the total is {int}', function (total) { if (this.total !== total) throw new Error('it is ' + this.total); });
After({ name: 'keep a picture' }, async function () { await this.attach(new Uint8Array([137, 80, 78, 71]), 'image/png'); });
`,
});

const bdd = (cwd) => run(['test', '--no-inherit', '--steps', 'steps/*.js', 'features/'], { cwd });

test('the Cucumber HTML report tells each project what became of its scenarios', async ({ page }) => {
  const cwd = await suite('title = "Our cart"');
  const result = await bdd(cwd);
  assert.equal(result.code, 1, result.text);
  await page.goto(pathToFileURL(join(cwd, 'out/index.html')).href);
  assert.equal(await page.title(), 'Our cart');
  await page.getByText('33.3% (2 / 6) passed').waitFor();
  const text = await page.locator('body').innerText();
  for (const shown of ['[one]:features/cart.feature', '[two]:features/cart.feature', 'One </script> item',
    'it is 5', "When('they pay'"]) assert.ok(text.includes(shown), `${shown}\n${text}`);
});

test('attachments of the Cucumber HTML report may be files beside it', async () => {
  const cwd = await suite('externalAttachments = true\nattachmentsBaseURL = "https://example.com/kept"');
  await bdd(cwd);
  const [picture, ...others] = await readdir(join(cwd, 'out/index-data'));
  assert.deepEqual(others, [], 'the same picture is kept once');
  const html = await readFile(join(cwd, 'out/index.html'), 'utf8');
  assert.ok(html.includes(`"url":"https://example.com/kept/${picture}"`), picture);
  assert.ok(!html.includes('iVBORw=='));
});

test('attachments may be left out of the Cucumber HTML report', async () => {
  const cwd = await suite('skipAttachments = ["image/png"]');
  await bdd(cwd);
  assert.ok(!(await readFile(join(cwd, 'out/index.html'), 'utf8')).includes('"attachment":'));
});
