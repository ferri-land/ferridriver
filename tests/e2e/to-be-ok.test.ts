// `expect(response).toBeOK()` says what was asked, what came back, and the
// answer itself where it is text.

import { expect, test } from '@ferridriver/test';

test('a response that is not ok fails with the request, the status and the text', async ({ request, baseURL }) => {
  const response = await request.get('/fx/control/none/key');
  const error = await expect(response).toBeOK().catch((e) => e);
  expect(error.message).toContain('expect(response).toBeOK() failed');
  expect(error.message).toContain(`→ GET ${baseURL}/fx/control/none/key`);
  expect(error.message).toContain('← 404 Not Found');
  expect(error.message).toContain('Response text:\nunknown control');
  await expect(response).not.toBeOK();
});

test('what is not a response rejects, and does not throw', async ({ page, request }) => {
  const promise = request.get('/fx/landed');
  for (const wrong of [page, promise]) {
    const asserted = (expect(wrong) as any).toBeOK();
    const error = await asserted.catch((e: Error) => e);
    expect(error.message).toContain('toBeOK can be only used with APIResponse object');
  }
  await promise;
});
