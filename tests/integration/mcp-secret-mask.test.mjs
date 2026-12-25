import assert from 'node:assert/strict';
import { test } from '@ferridriver/test';
import { workspace } from './support.mjs';
import { McpClient, dataUrl, ok } from './mcp-client.mjs';

test('a screenshot hides password fields once secrets are configured', async () => {
  const shots = async config => {
    const root = await workspace({ 'ferridriver.toml': config });
    const client = await McpClient.launch('cdp-pipe', `${root}/ferridriver.toml`);
    try {
      const images = [];
      for (const typed of ['a', 'aaaaaaaaaaaa']) {
        ok(await client.call('navigate', { url: dataUrl(`<input type="password" value="${typed}">`) }));
        const { content } = ok(await client.call('screenshot')).result;
        images.push(content.find(block => block.type === 'image').data);
      }
      return images;
    } finally { await client.close(); }
  };
  const [short, long] = await shots('');
  assert.notEqual(short, long, 'without a mask the length of a password shows');
  const [masked, alike] = await shots(
    '[secrets.scoped.APP_PASSWORD]\nvalue = "correct horse"\norigins = ["https://app.example.com"]\n');
  assert.equal(masked, alike);
});
