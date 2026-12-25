import { test, expect } from '@ferridriver/test';

const failure = async (action: Promise<unknown>) => action.then(() => 'done', (error: Error) => error.message);

test('force does not click an element that has no box', async ({ page }) => {
  await page.setContent('<button style="display:none" onclick="window.clicked = true">Go</button>');
  const button = (await page.$('button'))!;
  for (const act of [
    () => button.click({ force: true }),
    () => button.hover({ force: true }),
    () => page.click('button', { force: true }),
    () => page.locator('button').click({ force: true }),
    () => page.locator('button').click({ force: true, position: { x: 1, y: 1 } }),
  ])
    expect(await failure(act())).toContain('Element is not visible');
  expect(await page.evaluate('window.clicked')).toBeUndefined();
});

test('force does not click outside of the viewport', async ({ page }) => {
  await page.setContent('<button style="position:fixed;left:-500px;width:50px;height:20px">Go</button>');
  expect(await failure((await page.$('button'))!.click({ force: true }))).toContain('Element is outside of the viewport');
  expect(await failure(page.click('button', { force: true }))).toContain('Element is outside of the viewport');
});

test('force still clicks what is covered, disabled or invisible but has a box', async ({ page }) => {
  await page.setContent(`<button style="visibility:hidden">Go</button>
    <div style="position:fixed;inset:0" onclick="window.covered = (window.covered || 0) + 1"></div>`);
  await (await page.$('button'))!.click({ force: true });
  await page.click('button', { force: true });
  expect(await page.evaluate('window.covered')).toBe(2);
});

test('an action on an element that left the page fails at once', async ({ page }) => {
  await page.setContent('<button>Go</button><input><input type="checkbox">');
  const button = (await page.$('button'))!;
  const input = (await page.$('input'))!;
  const box = (await page.$('[type=checkbox]'))!;
  await page.evaluate(() => { document.body.innerHTML = '<button>Another</button>'; });
  for (const act of [
    () => button.click(),
    () => button.click({ force: true }),
    () => button.dblclick(),
    () => button.hover(),
    () => input.fill('text'),
    () => box.check(),
  ])
    expect(await failure(act())).toContain('Element is not attached to the DOM');
});

test('an action on an element that leaves while it waits fails then', async ({ page }) => {
  await page.setContent('<button disabled>Go</button>');
  const button = (await page.$('button'))!;
  const clicking = failure(button.click());
  await page.evaluate(() => { document.querySelector('button')!.remove(); });
  expect(await clicking).toContain('Element is not attached to the DOM');
});

test('a handle to an element is an ElementHandle', async ({ page }) => {
  await page.setContent('<button onclick="window.clicked = true">Go</button><iframe srcdoc="in"></iframe>');
  const button = await page.evaluateHandle(() => document.querySelector('button')!);
  await button.click();
  expect(await page.evaluate('window.clicked')).toBe(true);
  expect(button.asElement()).toBe(button);
  expect(await button.evaluate((el: Element) => el.tagName)).toBe('BUTTON');
  expect(await (await button.getProperty('textContent')).jsonValue()).toBe('Go');

  const parent = await button.evaluateHandle((el: Element) => el.parentElement!);
  expect(await parent.innerHTML()).toContain('Go');
  const found = await page.waitForFunction(() => document.querySelector('iframe')) as any;
  expect(await found.contentFrame()).not.toBeNull();
  const held = await page.evaluateHandle(() => ({ button: document.querySelector('button'), one: 1 }));
  expect(await (await held.getProperty('button') as any).innerText()).toBe('Go');
  expect((await held.getProperty('one')).asElement()).toBeNull();
  expect((held as any).click).toBeUndefined();
});

test.describe(() => {
  test.describe('named', () => {
    test('a group without a title is not in the title', ({}, info) => {
      expect(info.titlePath.slice(-2)).toEqual(['named', 'a group without a title is not in the title']);
    });
  });
});

test.describe.serial(() => {
  let ran = 0;
  test('first', () => { ran += 1; });
  test('second', () => { expect(ran).toBe(1); });
});

const own = test.extend<{}, { playwright: { mine: boolean } }>({
  playwright: [async ({}: any, use: any) => use({ mine: true }), { scope: 'worker' }],
} as any) as any;

own('a suite may have a playwright fixture of its own', async ({ playwright }: any) => {
  expect(playwright.mine).toBe(true);
});
