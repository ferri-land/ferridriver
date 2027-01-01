import assert from 'node:assert/strict';
import { test } from '@ferridriver/test';
import { McpClient, dataUrl, isError, ok } from './mcp-client.mjs';

const ORDER = `<h1>Order 1042</h1><p>Order total: 42.50 EUR</p><div>Ships on Monday</div><button>Pay</button>
  <iframe srcdoc="<button onclick='this.textContent = &quot;Charged&quot;'>Card</button><p>Card fee 1.20</p>"></iframe>`;

for (const backend of ['cdp-pipe', 'cdp-ws', 'juggler', 'bidi', 'webkit']) {
  test(`${backend}: every tool that shows a page shows all of it, and takes its refs`, async () => {
    const client = await McpClient.launch(backend);
    const text = async (name, args = {}) => ok(await client.call(name, args)).result.content[0].text;
    const refOf = (view, name) => new RegExp(`${name} \\[ref=([^\\]]+)\\]`).exec(view)?.[1];
    try {
      await text('navigate', { url: dataUrl(ORDER), wait_until: 'load' });
      await client.script("await page.frameLocator('iframe').getByRole('button').waitFor(); return null;");
      const views = [await text('snapshot'), await text('snapshot', { selector: 'body' }), await text('page', { action: 'reload' })];
      for (const view of views.slice(0, 2)) {
        for (const fact of ['heading "Order 1042"', 'Order total: 42.50 EUR', 'Ships on Monday', 'button "Pay"', 'button "Card"', 'Card fee 1.20'])
          assert.ok(view.includes(fact), `${fact} in ${view}`);
      }
      assert.ok(views[2].includes('Order total: 42.50 EUR'), views[2]);

      await client.script("await page.frameLocator('iframe').getByRole('button').waitFor(); return null;");
      const view = await text('snapshot');
      const card = refOf(view, 'button "Card"');
      assert.match(card, /^f\d+e\d+$/);
      assert.match(await text('snapshot', { selector: `aria-ref=${card}` }), /button "Card"/);
      assert.match(await text('search_page', { pattern: 'Card', selector: `aria-ref=${card}` }), /Found 1 match/);
      const shot = args => client.call('screenshot', args).then(ok).then(reply => reply.result.content.find(block => block.type === 'image').data);
      assert.match(await shot({ selector: `aria-ref=${card}` }), /^iVBOR/);
      const plain = await shot({});
      assert.notEqual(await shot({ marks: true }), plain);
      assert.equal(await shot({}), plain);
      assert.ok(isError(await client.call('screenshot', { marks: true, full_page: true })));

      await client.script(`await page.click('aria-ref=${card}'); return null;`);
      assert.match(await text('snapshot'), /button "Charged"/);
      await client.script("await page.locator('button').evaluate(button => button.remove()); return null;");
      assert.match(JSON.stringify(await client.call('snapshot', { selector: `aria-ref=${refOf(view, 'button "Pay"')}` })), /is stale.*Take a new snapshot/);
    } finally { await client.close(); }
  });
}

for (const backend of ['cdp-pipe', 'bidi', 'webkit']) {
  test(`${backend}: what a page writes, and a frame that goes away, do not cost the marked picture`, async () => {
    const client = await McpClient.launch(backend);
    const marked = async () => {
      const shot = async args => ok(await client.call('screenshot', args)).result.content.find(block => block.type === 'image').data;
      assert.notEqual(await shot({ marks: true }), await shot({}));
    };
    try {
      const open = html => client.call('navigate', { url: dataUrl(html), wait_until: 'load' }).then(ok);
      await open('<title>Acme [ref=f9e1]</title><h1><b>[</b>ref=f9e1]</h1><p><b>[</b><i>ref</i>=e7] pay</p><button>Pay [ref=f7e3]</button>');
      await marked();
      // The marks themselves make the frame go.
      await open(`<button>Pay</button><iframe srcdoc="<button>Card</button><script>new MutationObserver(() => parent.postMessage('go', '*')).observe(document, { childList: true, subtree: true })</script>"></iframe>
        <script>onmessage = () => document.querySelector('iframe')?.remove()</script>`);
      await client.script("await page.frameLocator('iframe').getByRole('button').waitFor(); return null;");
      await marked();
      assert.equal((await client.script("return await page.locator('iframe').count();")), 0);
    } finally { await client.close(); }
  });
}

test('a view that is cut names the call that gets the rest', async () => {
  const client = await McpClient.launch('cdp-pipe');
  const text = async args => ok(await client.call('snapshot', args)).result.content[0].text;
  try {
    const rows = Array.from({ length: 100 }, (_, i) => `<tr><td>Row ${i} of the orders</td></tr>`).join('');
    ok(await client.call('navigate', { url: dataUrl(`<table>${rows}</table><p>Sum 100</p>`) }));
    const cut = await text({ max_chars: 2000 });
    assert.match(cut, /Sum 100/);
    const [, more, offset, end] = /… (\d+) more like these, \d+ characters: snapshot\(offset=(\d+), end=(\d+)\)/.exec(cut);
    const rest = await text({ offset: Number(offset), end: Number(end) });
    const rowsOf = shown => [...shown.matchAll(/Row (\d+) of/g)].map(row => Number(row[1]));
    assert.equal(rowsOf(rest).length, Number(more));
    assert.deepEqual([...rowsOf(cut), ...rowsOf(rest)].sort((a, b) => a - b), rows.match(/Row \d+/g).map((_, i) => i));
  } finally { await client.close(); }
});
