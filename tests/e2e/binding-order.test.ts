import { test, expect } from '@ferridriver/test';

type Exposed = Record<string, (...args: unknown[]) => Promise<unknown>>;

test('an exposed function can wait for what a later call does', async ({ page }) => {
  let open!: () => void;
  const opened = new Promise<void>(resolve => { open = resolve; });
  await page.exposeFunction('waitUntilOpen', async () => {
    await opened;
    return 'opened';
  });
  await page.exposeFunction('open', () => open());
  await page.goto('/fx/inner');
  const answer = await page.evaluate(() => {
    const exposed = window as unknown as Exposed;
    const both = Promise.all([exposed.waitUntilOpen(), exposed.open()]).then(([first]) => first);
    const stuck = new Promise(resolve => setTimeout(() => resolve('stuck'), 5000));
    return Promise.race([both, stuck]);
  });
  expect(answer).toBe('opened');
});

test('calls of exposed functions start in the order they were made', async ({ page }) => {
  const started: number[] = [];
  await page.exposeFunction('start', async (index: number) => {
    started.push(index);
    await new Promise(resolve => setTimeout(resolve, index % 3));
    return index;
  });
  await page.goto('/fx/inner');
  const answers = await page.evaluate(() => {
    const exposed = window as unknown as Exposed;
    return Promise.all(Array.from({ length: 40 }, (_, index) => exposed.start(index)));
  });
  const inOrder = Array.from({ length: 40 }, (_, index) => index);
  expect(started).toEqual(inOrder);
  expect(answers).toEqual(inOrder);
});

test('what an action made the page call has begun when the action is done', async ({ page }) => {
  let calls = 0;
  await page.exposeFunction('called', () => ++calls);
  await page.goto('/fx/inner');
  await page.setContent('<button onfocus="called()" onblur="called()" onclick="called()">go</button>');
  const button = page.locator('button');
  for (let round = 0; round < 15; round++) {
    calls = 0;
    await button.focus();
    expect(calls).toBe(1);
    await button.blur();
    expect(calls).toBe(2);
    await button.dispatchEvent('click');
    expect(calls).toBe(3);
  }
});
