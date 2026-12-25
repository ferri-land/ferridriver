// A navigation started while another is still in flight cancels the
// older one. That cancellation, and the requests of the older document,
// belong to the navigation that was cancelled and not the new one.
import { test, expect } from '@ferridriver/test';

const ORIGIN = 'http://127.0.0.1:47831';
const HOST = `${ORIGIN}/frames/one-frame.html`;

test('goto lands on its own document while another navigation is pending', async ({ page }) => {
  for (let round = 0; round < 5; round++) {
    await page.goto(`${ORIGIN}/empty.html`);
    // Assigning location only asks the renderer to navigate; until its
    // request is out, the goto below can start first and be the one
    // cancelled, which is a different scenario. So is the slow document
    // arriving first, which its delay rules out.
    await Promise.all([
      page.waitForRequest(`${ORIGIN}/fx/slow?ms=10000`),
      page.evaluate((url: string) => { location.href = url; }, `${ORIGIN}/fx/slow?ms=10000`),
    ]);
    const response = await page.goto(HOST);
    expect(response!.url()).toBe(HOST);
    expect(response!.status()).toBe(200);
    expect(page.url()).toBe(HOST);
    expect(await page.frame('child')!.title()).toBe('Inner Frame');
  }
});

test('goto lands on its own document while the last one is still loading', async ({ page }) => {
  for (let round = 0; round < 3; round++) {
    await page.goto(`${ORIGIN}/empty.html`);
    const key = `overlap-${round}-${Date.now()}`;
    await Promise.all([
      page.waitForNavigation({ waitUntil: 'commit' }),
      page.evaluate((url: string) => { location.href = url; }, `${ORIGIN}/fx/control/page/${key}`),
    ]);
    const release = page.request.get(`${ORIGIN}/fx/control/release/${key}`);
    const response = await page.goto(HOST);
    await release;
    expect(response!.url()).toBe(HOST);
    expect(page.url()).toBe(HOST);
    expect(await page.frame('child')!.title()).toBe('Inner Frame');
  }
});

test('reload and history answer with the page document, not a frame inside it', async ({ page }) => {
  await page.goto(`${ORIGIN}/empty.html`);
  await page.goto(HOST);
  expect((await page.reload())!.url()).toBe(HOST);
  expect((await page.goBack())!.url()).toBe(`${ORIGIN}/empty.html`);
  expect((await page.goForward())!.url()).toBe(HOST);
});

test('the listeners know of a document once goto has it', async ({ page }) => {
  await page.route('**/*', route => route.fulfill({ contentType: 'text/html', body: '<script>1</script>there' }));
  let told: string[] = [];
  page.on('response', response => told.push(`response ${response.url()}`));
  page.on('framenavigated', frame => told.push(`navigated ${frame.url()}`));
  page.on('domcontentloaded', () => told.push('parsed'));
  page.on('load', () => told.push('loaded'));
  for (let i = 0; i < 10; i++) {
    const url = `http://acme.test/${i}`;
    told = [];
    await page.goto(url);
    expect([...told].sort(), url).toEqual(['loaded', `navigated ${url}`, 'parsed', `response ${url}`]);
    expect(told.indexOf('parsed'), url).toBeLessThan(told.indexOf('loaded'));
  }
});
