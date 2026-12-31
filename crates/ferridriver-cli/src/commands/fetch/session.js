// Reads one page in a session's browser, in a tab of its own. What it answers with is
// what `visit.rs` reads itself where the browser is its own.
const { url, wants, structured, extract, settle, scroll, consent, load } = args[0];
const page = await context.newPage();
const stable = () => load.settle ? page.evaluate(`(${settle})({ quiet: 100, most: 5000, waits: true })`) : undefined;
try {
  page.setDefaultTimeout(load.timeout);
  const response = await page.goto(url, { waitUntil: load.waitUntil, timeout: load.timeout });
  await stable();
  if (load.consent) {
    for (const frame of page.frames()) {
      if (await frame.evaluate(`(${consent})(${JSON.stringify(load.consent)})`).catch(() => null)) break;
    }
    await stable();
  }
  if (load.waitFor) {
    await page.locator(load.waitFor).first().waitFor();
    await stable();
  }
  for (let at = 0, ends = 0; at < load.screens && ends < 2; at++) {
    ends = (await page.evaluate(`(${scroll})()`)) ? ends + 1 : 0;
    await stable();
  }
  const element = structured.selector ? page.locator(structured.selector).first() : undefined;
  const said = structured.include.length ? await page.extractStructured(structured) : { title: await page.title() };
  return {
    status: response?.status() ?? 0,
    finalUrl: page.url(),
    said,
    html: wants.html ? (element ? await element.evaluate(e => e.outerHTML) : await page.content({ includeShadow: true })) : null,
    pdf: wants.pdf ? (await page.pdf(wants.pdf)).toString('base64') : null,
    screenshot: wants.screenshot ? (await (element ?? page).screenshot(element ? {} : wants.screenshot)).toString('base64') : null,
    data: extract ? (element && !extract.options.next ? await element.extract(extract.spec) : await page.extract(extract.spec, extract.options)) : null,
  };
} finally {
  await page.close();
}
