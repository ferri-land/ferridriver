import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { test } from '@ferridriver/test';
import { passed, run, workspace } from './support.mjs';

const FEATURE = `Feature: Cart
  @smoke
  Scenario: add
    Given an empty cart
    When I add 2 cups
    Then there are 2 cups
  @flaky
  Scenario: fails at first
    Given it works the second time
`;
const STEPS = `const { Given, When, Then } = require('@cucumber/cucumber');
Given('an empty cart', function () { this.cart = []; });
When('I add {int} cups', function (count) { this.cart.push(count); });
Then('there are {int} cups', function (count) { if (this.cart[0] !== count) throw new Error(this.cart); });
Given('it works the second time', function () { if (this.testInfo.retry === 0) throw new Error('not yet'); });
`;
const project = config => workspace({ ...config, 'features/cart.feature': FEATURE, 'features/support/steps.js': STEPS });
const bdd = (cwd, ...args) => run(['test', ...args], { cwd });

const PROFILES = {
  default: { tags: '@smoke', format: ['progress', 'json:out/cucumber.json'], worldParameters: { url: 'x' } },
  all: { retry: 1, retryTagFilter: '@flaky', parallel: 2 },
};

for (const [name, source] of Object.entries({
  'cucumber.json': JSON.stringify(PROFILES),
  'cucumber.yaml': 'default:\n  tags: "@smoke"\n  format: [progress, "json:out/cucumber.json"]\n'
    + 'all:\n  retry: 1\n  retryTagFilter: "@flaky"\n  parallel: 2\n',
  'cucumber.cjs': `module.exports = ${JSON.stringify(PROFILES)};`,
  'cucumber.mjs': `export default ${JSON.stringify(PROFILES.default)};\nexport const all = ${JSON.stringify(PROFILES.all)};`,
  'cucumber.js': `export default async function () { return ${JSON.stringify(PROFILES)}; }`,
})) {
  test(`${name} is the configuration of a cucumber project, with its profiles`, async () => {
    const cwd = await project({ [name]: source });
    const usual = await bdd(cwd);
    passed(usual);
    assert.match(usual.text, /1 passed/);
    const report = JSON.parse(await readFile(join(cwd, 'out/cucumber.json'), 'utf8'));
    assert.deepEqual(report[0].elements.map(scenario => scenario.name), ['add']);
    const all = await bdd(cwd, '--profile', 'all');
    passed(all);
    assert.match(all.text, /1 flaky/);
    assert.match(all.text, /1 passed/);
  });
}

test('only scenarios with the tags of retryTagFilter are run again', async () => {
  const cwd = await project({ 'cucumber.json': JSON.stringify({ default: { retry: 1, retryTagFilter: '@other' } }) });
  const result = await bdd(cwd);
  assert.equal(result.code, 1, result.text);
  assert.match(result.text, /1 failed/);
});

test('an option cucumber-js does not have is refused by name', async () => {
  const cwd = await project({ 'cucumber.json': JSON.stringify({ default: { tag: '@smoke' } }) });
  const result = await bdd(cwd);
  assert.notEqual(result.code, 0);
  assert.match(result.text, /cucumber\.json: profile "default": cucumber-js has no option "tag"/);
});

test('atMostOnePicklePerTag keeps scenarios with a tag apart', async () => {
  const cwd = await workspace({
    'ferridriver.toml': '[test]\nworkers = 4\nfullyParallel = true\nbdd.steps = "steps.js"\ntestMatch = "*.feature"\n'
      + '[scripting]\nallowWrite = ["."]\nallowRead = ["."]\n',
    'one.feature': `Feature: One at a time\n${[1, 2, 3].map(n => `  @db\n  Scenario: s${n}\n    Given I use it\n`).join('')}`,
    'steps.js': `const { Given, setParallelCanAssign, parallelCanAssignHelpers } = require('@cucumber/cucumber');
const fs = require('node:fs');
setParallelCanAssign(parallelCanAssignHelpers.atMostOnePicklePerTag(['@db', '@net']));
Given('I use it', async function () {
  if (fs.existsSync('in-use')) throw new Error('somebody else is using it');
  fs.writeFileSync('in-use', '');
  await new Promise(done => setTimeout(done, 150));
  fs.rmSync('in-use');
});
`,
  });
  passed(await run(['test', '--no-inherit'], { cwd }));
});

// A browser that cannot start fails any scenario that is given a page.
const WITHOUT = '[test]\nbdd.steps = "*.js"\ntestMatch = "*.feature"\n[test.use]\nlaunchOptions.executablePath = "/nonexistent/browser"\n';

test('a scenario gets a browser only if its steps can come by the page', async () => {
  const suite = steps => workspace({ 'ferridriver.toml': WITHOUT, 'a.feature': 'Feature: A\n  Scenario: a\n    Given I do\n', 'steps.js': steps });
  const without = [
    `Given('I do', function () { this.cart = {}; this.cart.tea = 1; });`,
    `const add = world => { world.cart = 1; }; Given('I do', function () { add(this); });`,
    `Before(function () { this.started = true; }); Given('I do', () => {});`,
  ];
  for (const steps of without) passed(await run(['test', '--no-inherit'], { cwd: await suite(steps) }));
  const with_ = [
    `Given('I do', function () { return this.page.goto('about:blank'); });`,
    `const go = world => world.page.goto('about:blank'); Given('I do', function () { return go(this); });`,
    `class Shop { get title() { return this.page.title(); } } setWorldConstructor(Shop); Given('I do', function () { return this.title; });`,
    `Before(function () { return this.context.clearCookies(); }); Given('I do', () => {});`,
  ];
  for (const steps of with_) {
    const result = await run(['test', '--no-inherit'], { cwd: await suite(steps) });
    assert.notEqual(result.code, 0, steps);
    assert.match(result.text, /nonexistent/);
  }
});

test('built-in steps that ask an API need no browser', async () => {
  const cwd = await workspace({
    'ferridriver.toml': '[test]\ntestMatch = "*.feature"\n[test.use]\nlaunchOptions.executablePath = "/nonexistent/browser"\n',
    'a.feature': 'Feature: A\n  Scenario: a\n    Given I remember "tea" as "item"\n    And I remember "$item" as "again"\n',
  });
  passed(await run(['test', '--no-inherit'], { cwd }));
});
