import assert from 'node:assert/strict';
import { firefox, test } from '@ferridriver/test';
import { fixtureServer } from './fixture-server.mjs';

const CONTEXTS = 16;

test('Firefox applies credentials independently to concurrent contexts', async () => {
  // Firefox starts a process for each context, one after the other.
  test.setTimeout(120_000);
  const server = await fixtureServer();
  const browser = await firefox().launch({ headless: true });
  const signIn = async () => {
    const context = await browser.newContext({});
    try {
      const page = await context.newPage();
      await context.setHTTPCredentials({ username: 'user', password: 'pass' });
      const response = await page.goto(`${server.url}/fx/auth`);
      return { status: response?.status(), body: await page.evaluate(() => document.body.textContent) };
    } finally {
      await context.close();
    }
  };
  try {
    const answers = await Promise.all(Array.from({ length: CONTEXTS }, signIn));
    assert.equal(answers.length, CONTEXTS);
    for (const { status, body } of answers) {
      assert.equal(status, 200, body);
      assert.ok(body.includes('AUTHED'), body);
    }
  } finally {
    await browser.close();
    await server.close();
  }
});
