// Custom TypeScript step for the `custom_ts_steps.feature` smoke test.
// Verifies that user-supplied TS steps load via the rolldown bundle and
// coexist with the built-in Rust step registry.

import { expect, type Locator } from "@ferridriver/test";

interface World {
  page: { goto: (url: string) => Promise<unknown> };
}

Given("I am on a blank page", async (world: World) => {
  await world.page.goto("about:blank");
});

When("I hurriedly click {element}", async ({}, button: Locator) => {
  await button.click({ timeout: 2000 });
});

Then("steps in TypeScript are given the page {string}", async ({ page }, title: string) => {
  await expect(page).toHaveTitle(title);
});
