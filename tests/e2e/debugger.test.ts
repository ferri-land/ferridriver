import { expect, test } from '@ferridriver/test';

const changed = (context: any) => new Promise<void>(resolve => context.debugger.once('pausedstatechanged', () => resolve()));

test('requestPause holds the next call of a page', async ({ page, context }) => {
  await page.setContent('<button onclick="document.title += \'x\'">click me</button>');
  const paused = changed(context);
  await context.debugger.requestPause();
  const click = page.locator('button').click();
  await paused;
  const details = context.debugger.pausedDetails();
  expect(details?.title).toMatch(/click/i);
  expect(details?.location.file).toContain('debugger.test');
  // What looks at the page meanwhile goes through, and finds the click not done.
  expect(await page.title()).toBe('');

  const resumed = changed(context);
  await context.debugger.resume();
  await Promise.all([resumed, click]);
  expect(context.debugger.pausedDetails()).toBeNull();
  expect(await page.title()).toBe('x');
});

test('next stops at the call after, also at an assertion', async ({ page, context }) => {
  await page.setContent('<input>');
  let paused = changed(context);
  await context.debugger.requestPause();
  const done = (async () => {
    await page.locator('input').fill('a');
    await expect(page.locator('input')).toHaveValue('a');
  })();
  await paused;
  expect(context.debugger.pausedDetails()?.title).toMatch(/fill/i);

  const titles: string[] = [];
  const held = new Promise<void>(resolve =>
    context.debugger.on('pausedstatechanged', () => {
      const details = context.debugger.pausedDetails();
      if (!details) return;
      titles.push(details.title);
      resolve();
    }),
  );
  await context.debugger.next();
  await held;
  expect(titles[0]).toMatch(/toHaveValue/);
  await context.debugger.resume();
  await done;
});
