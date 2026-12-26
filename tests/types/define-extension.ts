// Checked by the compiler alone: what `defineExtension` infers and refuses.

import { type ExtensionFixtures, type StandardSchema, defineExtension } from '@ferridriver/extension';

declare const num: StandardSchema<number>;
declare const user: StandardSchema<{ user: string }, { user: string; at: Date }>;
declare const token: StandardSchema<{ token: string }>;
export default defineExtension({
  name: 'acme', permissions: { net: ['x.example.com'], page: 'control' }, settings: token,
  tools: {
    login: { description: 'd', input: user, run: async ({ input, page, settings, signal }) => {
      input.at.getTime(); signal.throwIfAborted(); await page.goto(settings.token);
      // @ts-expect-error no such field
      input.nope;
      return 1; } },
    // @ts-expect-error a string is no number
    wrong: { description: 'd', output: num, run: async () => 'text' },
    json: { description: 'd', input: { type: 'object' }, run: ({ input }) => input },
    other: { description: 'd', run: (call) => {
      // @ts-expect-error `run` was not asked for
      call.run('git'); return 2; } },
  },
  hooks: {
    approval: {
      filter: { urls: ['**/pay'] },
      run: ({ event, settings }) => (event.kind === 'form_submit' ? { refuse: settings.token } : undefined),
    },
    'locator:failed': { run: async ({ event }) => ({ selector: event.selector.toLowerCase() }) },
    // @ts-expect-error it is asked about tools, not URLs
    'tool:before': { filter: { urls: ['**'] }, run: () => {} },
    // @ts-expect-error nothing can be refused once it has happened
    'tool:after': { run: () => ({ refuse: 'too late' }) },
  },
});

export const more = defineExtension({
  name: 'more',
  permissions: { secrets: ['API_TOKEN'], sidecars: ['mailbox'], run: ['git status'] },
  commands: {
    sync: {
      description: 'd',
      run: async ({ args, run, secrets, sidecars }) => {
        const mailbox = await sidecars.connect('mailbox');
        await mailbox.send('sync', { token: secrets.API_TOKEN });
        // @ts-expect-error it was not asked for
        secrets.OTHER;
        return (await run('git', ['status', ...args])).stdout;
      },
    },
  },
  reporters: { log: { run: ({ event }) => event.type } },
  config: { test: { bdd: { builtinSteps: false } } },
  test: './test.ts',
  modules: { webdriverio: './webdriverio.ts' },
});

export const fixtures: ExtensionFixtures<{ account: string }> = {
  account: async ({ page }, use) => use(await page.title()),
};
