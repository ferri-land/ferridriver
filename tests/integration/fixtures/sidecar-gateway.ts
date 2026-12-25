// Tools over a sidecar: requests, and events that it pushes.

import { defineExtension, jsonSchema } from '@ferridriver/extension';

import type { Sidecars } from '@ferridriver/test';

const open = (sidecars: Sidecars) => sidecars.connect('gateway');
const request = jsonSchema<{ method: string; params?: unknown }>({ type: 'object', required: ['method'] });
const awaited = jsonSchema<{ event: string; params?: unknown }>({ type: 'object', required: ['event'] });

export default defineExtension({
  name: 'gateway',
  permissions: { sidecars: ['gateway'] },
  tools: {
    ping: { description: 'Ping it', run: async ({ sidecars }) => {
      const gateway = await open(sidecars);
      return { ok: (await gateway.send<{ ok: boolean }>('ping')).ok, name: gateway.name() };
    } },
    call: { description: 'Any request', input: request, run: async ({ input, sidecars }) =>
      (await open(sidecars)).send(input.method, input.params) },
    roundtrip: { description: 'An event it pushes', input: awaited, run: async ({ input, sidecars }) => {
      const gateway = await open(sidecars);
      const heard = new Promise((resolve) => { const off = gateway.on(input.event, (params: unknown) => { off(); resolve(params); }); });
      await gateway.send('emit', input.params);
      return heard;
    } },
    other: { description: 'One it was not granted', run: ({ sidecars }) => sidecars.connect('other').catch((error: Error) => error.message) },
    close: { description: 'Close it', run: async ({ sidecars }) => { await (await open(sidecars)).close(); } },
  },
});
