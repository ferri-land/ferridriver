// What a browser can do, asked before a call, and the same reasons on the error of the call.

import { describe, expect, test } from "bun:test";
import { chromium, firefox, lightpanda } from "../index.js";
import { launchForBackend } from "./_helpers.ts";

const BACKENDS = process.env.FERRIDRIVER_BACKEND
  ? [process.env.FERRIDRIVER_BACKEND]
  : ["cdp-pipe", "juggler"];

test("a browser type answers without starting a browser", () => {
  expect(chromium().supports("pdf")).toBe(true);
  expect(chromium().support("pdf")).toEqual({ state: "yes" });
  expect(firefox().support("session.cdp")).toMatchObject({ state: "no", instead: "use Chromium" });
  expect(lightpanda().supports("timezone")).toBe(false);
});

test("an unknown name is an error that names the closest one", () => {
  expect(() => chromium().supports("timezon")).toThrow(/did you mean "timezone"/);
});

describe.each(BACKENDS)("%s", backend => {
  test("a call the browser lacks a feature for rejects with that feature", async () => {
    const browser = await launchForBackend(backend);
    try {
      const page = await browser.newPage();
      const support = browser.support("coverage");
      const outcome = await page.coverage.startJSCoverage().then(
        () => null,
        (error: unknown) => error,
      );
      if (browser.supports("coverage")) {
        expect(outcome).toBeNull();
      } else {
        const { state: _, ...reasons } = support;
        expect(outcome).toMatchObject({ feature: "coverage", ...reasons });
        expect((outcome as Error).message).toMatch(/has no coverage: .*Instead: use Chromium$/);
      }
    } finally {
      await browser.close();
    }
  });
});
