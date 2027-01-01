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

test('a view that is cut names the call that gets the rest', async () => {
  const client = await McpClient.launch('cdp-pipe');
  const text = async args => ok(await client.call('snapshot', args)).result.content[0].text;
  try {
    const rows = Array.from({ length: 100 }, (_, i) => `<tr><td>Row ${i} of the orders</td></tr>`).join('');
    ok(await client.call('navigate', { url: dataUrl(`<table>${rows}</table><p>Sum 100</p>`) }));
    const cut = await text({ max_chars: 2000 });
    assert.match(cut, /Sum 100/);
    const [, more, offset, chars] = /… (\d+) more like these, \d+ characters: snapshot\(offset=(\d+), max_chars=(\d+)\)/.exec(cut);
    const rest = await text({ offset: Number(offset), max_chars: Number(chars) });
    assert.ok(rest.includes(`Row ${100 - Number(more)} of`) && rest.includes('Row 99 of'), rest);
  } finally { await client.close(); }
});
