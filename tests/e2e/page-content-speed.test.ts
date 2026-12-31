import { expect, test } from '@ferridriver/test';

// Compared with work of the same page in the same run, since a machine under load is slow
// at everything. What this catches is a pass that costs several times what it did, or
// that grows faster than the page.

const section = `<section class="card"><h2>A heading</h2><div><p>Some text about it with <a href="/p">a link</a> and <b>more</b> <code>x</code>.</p>
  <ul><li>One</li><li><span>Two</span><ul><li>Three</li></ul></li></ul><div style="display:none"><p>Hidden</p></div>
  <pre><code>let a = 1;\n  call(a);</code></pre><table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table></div></section>`;

const fastest = async (times: number, run: () => Promise<number>) => {
  let least = Infinity;
  for (let i = 0; i < times; i++) least = Math.min(least, await run());
  return least;
};

test('reading a page costs a few times what visiting its styles does, however long it is', async ({ page }) => {
  await page.goto('/empty.html');
  const took = async (sections: number) => {
    await page.evaluate(([html, count]) => { document.body.innerHTML = (html as string).repeat(count as number); }, [section, sections] as const);
    const visiting = await fastest(5, () =>
      page.evaluate(() => {
        const started = performance.now();
        const visit = (element: Element): number => {
          const { display, opacity, visibility } = getComputedStyle(element);
          let length = display.length + opacity.length + visibility.length;
          for (const child of element.children) length += visit(child);
          return length;
        };
        visit(document.body);
        return performance.now() - started;
      }),
    );
    const reading = await fastest(5, async () => {
      const started = performance.now();
      const markdown = await page.markdown();
      expect(markdown.length).toBeGreaterThan(sections * 150);
      return performance.now() - started;
    });
    return { visiting, reading };
  };
  const small = await took(400);
  const large = await took(3200);
  test.info().annotations.push({ type: 'speed', description: JSON.stringify({ small, large }) });
  // Eight times the page: a pass that is linear takes about eight times as long.
  expect(large.reading / small.reading).toBeLessThan(20);
  // The clock of a page may tick in whole milliseconds. This is of a debug build, whose
  // conversion takes far longer than the visit.
  expect(large.reading / Math.max(large.visiting, 1)).toBeLessThan(80);
});

test('a budget keeps a huge page from being read whole', async ({ page }) => {
  await page.goto('/empty.html');
  await page.evaluate(html => { document.body.innerHTML = (html as string).repeat(6000); }, section);
  const whole = await fastest(3, async () => {
    const started = performance.now();
    await page.markdown();
    return performance.now() - started;
  });
  const start = await fastest(3, async () => {
    const started = performance.now();
    expect((await page.markdown({ maxChars: 5000 })).length).toBeLessThan(5100);
    return performance.now() - started;
  });
  expect(start).toBeLessThan(whole / 5);
});
