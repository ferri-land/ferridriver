import assert from 'node:assert/strict';
import { test } from '@ferridriver/test';
import { passed, run, workspace } from './support.mjs';

const suite = (files, settings = '') => workspace({
  'ferridriver.toml': `[test]
testMatch = "features/**/*.feature"
bdd.steps = "features/**/*.ts"
workers = 4
fullyParallel = true
bdd.builtinSteps = false
${settings}`,
  ...files,
});

const PLAY = `Feature: Play
  Scenario: start
    When I play
`;
const step = (says, options = '') => `When('I play', ${options}async () => { console.log('${says}'); });\n`;
const bdd = (cwd, ...args) => run(['test', '--no-inherit', ...args], { cwd });

test('a step is for the scenarios with its tags, and those of its createBdd()', async () => {
  const cwd = await suite({
    'features/game.feature': `@game\n${PLAY}`,
    'features/video.feature': `@video @hd\n${PLAY}`,
    'features/steps.ts': `import { createBdd } from 'playwright-bdd';
${step('a game', "{ tags: '@game' }, ")}
const { When: Video, Before } = createBdd(undefined, { tags: '@video' });
Video('I play', { tags: '@hd' }, async () => { console.log('a video'); });
Video('I play', { tags: 'not @hd' }, async () => { console.log('never'); });
Before(async () => { console.log('before a video'); });
`,
  });
  const result = await bdd(cwd);
  passed(result);
  for (const said of [/a game/g, /a video/g, /before a video/g]) {
    assert.equal(result.text.match(said)?.length, said.source === 'a video' ? 2 : 1, result.text);
  }
  assert.doesNotMatch(result.text, /never/);
});

test('a directory called by a tag has its features tagged and its steps to itself', async () => {
  const cwd = await suite({
    'features/@game/game.feature': PLAY,
    'features/@game/steps.ts': step('a game'),
    'features/@video.feature': PLAY,
    'features/@video.steps.ts': step('a video'),
  });
  const all = await bdd(cwd);
  passed(all);
  assert.match(all.text, /a game/);
  assert.match(all.text, /a video/);
  const one = await bdd(cwd, '--tag', '@game');
  passed(one);
  assert.match(one.text, /1 passed/);
  assert.doesNotMatch(one.text, /a video/);
});

test('scenarios that hold the same lock do not run at once', async () => {
  const cwd = await suite({
    'features/lock.feature': `Feature: Locks
  Scenario: by a step 1
    When I use the shared account
  Scenario: by a step 2
    When I use the shared account
  @lock:account
  Scenario: by a tag
    When I use it too
`,
    'features/steps.ts': `import { existsSync, rmSync, writeFileSync } from 'node:fs';
const use = async () => {
  if (existsSync('in-use')) throw new Error('somebody else is using it');
  writeFileSync('in-use', '');
  await new Promise(done => setTimeout(done, 150));
  rmSync('in-use');
};
When('I use the shared account', { lock: ['account', 'other'] }, use);
When('I use it too', use);
`,
  }, '[scripting]\nallowWrite = ["."]\nallowRead = ["."]\n');
  passed(await bdd(cwd));
});

test('matchKeywords holds a definition to its keyword', async () => {
  const files = {
    'features/play.feature': `Feature: Play
  Scenario: start
    Given I sit down
    And I play
    * I play
`,
    'features/steps.ts': `Given('I sit down', async () => {});\n${step('played')}`,
  };
  passed(await bdd(await suite(files)));
  const strict = await bdd(await suite(files, 'bdd.matchKeywords = true\n'));
  assert.equal(strict.code, 1, strict.text);
  assert.match(strict.text, /undefined step/i);
  files['features/steps.ts'] = files['features/steps.ts'].replace('When(', 'defineStep(');
  passed(await bdd(await suite(files, 'bdd.matchKeywords = true\n')));
});

test('missingSteps decides about a scenario with an undefined step', async () => {
  const files = {
    'features/play.feature': `${PLAY}  Scenario: stop\n    When I stop\n`,
    'features/steps.ts': step('played'),
  };
  const fails = await bdd(await suite(files));
  assert.equal(fails.code, 1, fails.text);
  assert.match(fails.text, /1 passed/);
  const refused = await bdd(await suite(files, 'bdd.missingSteps = "fail-on-gen"\n'));
  assert.notEqual(refused.code, 0);
  assert.match(refused.text, /1 step\(s\) without a definition/);
  assert.match(refused.text, /When\('I stop'/);
  assert.doesNotMatch(refused.text, /played/);
  const skipped = await bdd(await suite(files, 'bdd.missingSteps = "skip-scenario"\n'));
  passed(skipped);
  assert.match(skipped.text, /1 skipped/);
});

test('a step that takes more than it can be given is refused', async () => {
  const more = `When('I play', async (world, table, more) => {});\n`;
  const result = await bdd(await suite({ 'features/play.feature': PLAY, 'features/steps.ts': more }));
  assert.notEqual(result.code, 0);
  assert.match(result.text, /takes 3 arguments and is given at most 2/);
  const unchecked = more.replace('async', '{ arityCheck: false }, async');
  passed(await bdd(await suite({ 'features/play.feature': PLAY, 'features/steps.ts': unchecked })));
});
