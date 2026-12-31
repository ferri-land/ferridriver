---
title: Built-in Steps
description: Every step ferridriver has built in, how they name what is on a page, and how to write scenarios that last.
---

# Built-in steps

The built-in steps say what a person does and sees. They name things as the page shows them, by role, name and label, so a scenario reads as the behaviour it is about and outlives a change of markup.

```gherkin title="tests/features/checkout.feature"
Feature: Checkout

  Scenario: Order what is in the cart
    Given requests to "/api/orders" are answered with:
      """json
      {"id": "ord_42"}
      """
    And I am on "/checkout"
    When I fill in the form:
      | Email          | ada@example.com |
      | Country        | Netherlands     |
      | Accept terms   | yes             |
    And I fill the "Card number" field in the "Payment" frame with "4242 4242 4242 4242"
    And I click the "Place order" button
    Then I should be on "/confirmation"
    And I should see the "Order confirmed" heading
    And a POST request to "/api/orders" should have been sent with:
      """json
      {"email": "ada@example.com"}
      """
```

```bash title="terminal"
ferridriver test tests/features/
ferridriver test --list-steps
```

A step waits until what it needs is there, as Playwright's locators and assertions do.

## Naming an element

`{element}` in the tables below stands for a phrase:

| Phrase | What it is |
| --- | --- |
| `the "Pay" button` | The button whose accessible name is `Pay` |
| `the "Email" field` | The input, textarea or select with this label or placeholder |
| `the dialog` | The only dialog |
| `the 2nd "Delete" button`, `the last row` | One of several |
| `the "Delete" button in the "Ada" row` | One inside another, as deep as it takes |
| `the "Card number" field in the "Payment" frame` | One inside an iframe, by its title or name |
| `the text "Out of stock"` | Any element with this text |
| `the element "[data-testid='total']"` | By [selector](/concepts/selectors), for what has no name |

These kinds have a name: button, link, field, dropdown, checkbox, radio button, switch, slider, option, heading, image, tab, tab panel, menu, menu item, dialog, section, form, navigation, header, footer, main content, sidebar, toolbar, list, table, column header, tree item, progress bar and frame.

A list item, row, cell, article, alert or status is told by the text in it.

A phrase has to find one element. If it finds more, the step fails and lists them. `{elements}` is a phrase for several, without the article: `I should see 3 "Delete" buttons in the "Cart" section`.

Steps of your own can take `{element}` too. In JavaScript it is a `Locator`:

```ts title="steps/cart.ts"
import type { Locator } from '@ferridriver/test';

When('I press and hold {element}', async ({ page }, target: Locator) => {
  await target.click({ delay: 1000 });
});
```

In Rust it is a `ferridriver_bdd::element::Element`, whose `locate(world)` gives the `Locator`.

## Remembering values

`I remember` keeps a value for the scenario, and `$name` puts it into any later step, table or doc string. `$$` is a dollar sign.

```gherkin
When I remember the "Order number" cell as "order"
And I go to "/orders/$order"
Then I should see "$order"
```

## All steps

### Navigation

| Step | |
| --- | --- |
| `I am on {string}` | Opens an address, relative to `baseURL` |
| `I go to {string}` | The same, as an action |
| `I go back` | |
| `I go forward` | |
| `I reload the page` | |
| `I should be on {string}` | What the address leaves out, such as the host or the query, is not compared |
| `I should not be on {string}` | |
| `the page title should be {string}` | |
| `the page title should contain {string}` | |

### Actions

| Step | |
| --- | --- |
| `I click {element}` | |
| `I double-click {element}` | |
| `I right-click {element}` | |
| `I tap {element}` | |
| `I hover over {element}` | |
| `I focus {element}` | |
| `I scroll to {element}` | |
| `I drag {element} to {element}` | |
| `I press {string}` | A key or a combination, such as `ControlOrMeta+A` |
| `I press {string} in {element}` | |

### Forms

| Step | |
| --- | --- |
| `I fill in the form:` | A row for each field: its label and its value. A checkbox takes `yes` or `no` |
| `I fill in these fields in {element}:` | The same, in one part of the page |
| `I fill {element} with {string}` | |
| `I fill {element} with:` | With the doc string that follows |
| `I clear {element}` | |
| `I type {string} into {element}` | Key by key |
| `I check {element}` | |
| `I uncheck {element}` | |
| `I select {string} from {element}` | By label or value |
| `I select these options from {element}:` | |
| `I upload {string} to {element}` | A path from the feature's directory |
| `I upload these files to {element}:` | |

### What is on the page

| Step | |
| --- | --- |
| `I should see {string}` | |
| `I should not see {string}` | |
| `I should see {string} in {element}` | |
| `I should not see {string} in {element}` | |
| `I should see:` | Each text in the table that follows |
| `I should see {element}` | |
| `I should not see {element}` | |
| `I should see {int} {elements}` | |
| `{element} should be {state}` | enabled, disabled, checked, focused, empty, editable, read-only, required, invalid, expanded, collapsed, selected, pressed or in view |
| `{element} should not be {state}` | |
| `{element} should contain {string}` | Its text, or what is filled in |
| `{element} should not contain {string}` | |
| `{element} should have the text {string}` | All of its text |
| `{element} should have the value {string}` | |
| `{element} should have the style {string} of {string}` | A CSS property as computed |
| `{element} should have the error {string}` | The error message a screen reader is given |
| `{element} should have the description {string}` | The accessible description |
| `{element} should have these options:` | |
| `{element} should have these items:` | |
| `{element} should have these rows:` | The columns the header names, all rows in order |
| `{element} should include these rows:` | At least these rows |

### Pictures and accessibility

| Step | |
| --- | --- |
| `I take a screenshot` | Of the whole page, attached to the report |
| `I take a screenshot of {element}` | |
| `the page should look like {string}` | Compares with the picture of that name, as `toHaveScreenshot` does |
| `{element} should look like {string}` | |
| `I take the page as Markdown` | Attached to the report |
| `the page should read:` | With this Markdown somewhere in it, as [`page.markdown()`](../api/data-tools.md) writes it |
| `{element} should read:` | |
| `{element} should have this structure:` | An [ARIA snapshot](https://playwright.dev/docs/aria-snapshots) |
| `the page should be accessible` | No violation of the rules of axe |

### Network

`{string}` is the end of an address, such as `/api/orders`, or a glob.

| Step | |
| --- | --- |
| `requests to {string} are answered with:` | With the doc string that follows, as JSON if it is |
| `requests to {string} are answered with status {int}` | |
| `requests to {string} are answered with status {int} and:` | |
| `requests to {string} are answered with the file {string}` | A path from the feature's directory |
| `requests to {string} fail` | |
| `requests are sent with these headers:` | |
| `I am offline` | |
| `I am back online` | |
| `a {word} request to {string} should have been sent` | |
| `a {word} request to {string} should have been sent with:` | With at least this JSON |
| `no {word} request to {string} should have been sent` | |

### APIs

Requests of the scenario's own have the cookies of the browser. A scenario that only has these launches none.

| Step | |
| --- | --- |
| `I send a {word} request to {string}` | |
| `I send a {word} request to {string} with:` | |
| `I send a {word} request to {string} with the form:` | |
| `the response status should be {int}` | |
| `the response should contain {string}` | |
| `the response should have:` | At least this JSON |
| `the response field {string} should be {string}` | A path such as `items[0].name` |
| `the response header {string} should contain {string}` | |

### Tabs, dialogs and downloads

| Step | |
| --- | --- |
| `I open a new tab` | |
| `I switch to the new tab` | The one a click has opened |
| `I switch to tab {int}` | Counted from 1 |
| `I close the tab` | |
| `there should be {int} tab(s)` | |
| `I accept dialogs` | From now on |
| `I dismiss dialogs` | |
| `I answer dialogs with {string}` | |
| `a dialog should have said {string}` | |
| `I download a file with {element}` | |
| `the downloaded file should be called {string}` | |
| `the downloaded file should contain {string}` | |

### Who and where

| Step | |
| --- | --- |
| `the window is {int}x{int}` | |
| `my language is {string}` | WebKit takes it only as [`@use(locale=...)`](/bdd/hooks) |
| `my time zone is {string}` | WebKit takes it only as [`@use(timezoneId=...)`](/bdd/hooks) |
| `I am at {float}, {float}` | Latitude and longitude |
| `I prefer a {word} color scheme` | `dark` or `light` |
| `I prefer reduced motion` | |

### Time

| Step | |
| --- | --- |
| `the time is {string}` | The clock of the page is set to it and goes on from there |
| `{duration} pass(es)` | `2 hours pass`, without the wait |
| `within {int} second(s), ...` | Any other step, repeated for as long |

### What a site remembers

| Step | |
| --- | --- |
| `the cookie {string} is {string}` | |
| `the cookie {string} should be {string}` | |
| `there should be no cookie {string}` | |
| `I clear my cookies` | |
| `the stored value {string} is {string}` | In `localStorage` |
| `the stored value {string} should be {string}` | |
| `I save the session as {string}` | Cookies and storage, to start another scenario from |
| `I have the session {string}` | |

### Values

| Step | |
| --- | --- |
| `I remember {string} as {string}` | |
| `I remember {element} as {string}` | Its value or its text |
| `I remember this data of the page as {string}:` | By a [spec of `page.extract()`](../api/data-tools.md#typed-data) in the doc string, as JSON |

## Writing scenarios that last

- **One behaviour each.** A scenario with several `When` and `Then` pairs is several scenarios.
- **Say what, not how.** `When I place the order` in a step of your own beats six clicks. Use the built-in steps for what is particular to this scenario, and your own for what many share.
- **Put the state in `Given`.** Set up through an API, a cookie or a saved session rather than through the pages. It is faster and fails for fewer reasons.
- **Name what the scenario is about.** `the "Delete" button in the "Ada" row` holds when a row is added; `the 2nd button` does not.
- **Do not wait.** There is no step to sleep. If something takes longer than the timeout, say so with `within 30 seconds, ...`.
- **Keep selectors out.** `the element "..."` is for what a person could not name. If you need it often, the page likely lacks names that people with a screen reader miss too.

## Steps of your own with the same words

A step of your suite goes before a built-in one that matches the same text. Set `builtinSteps = false` under `[test]` in `ferridriver.toml` to do without them altogether. Suites configured in `playwright.config.ts` with `defineBddConfig` or `defineBddProject` have none.

## Learn more

- [BDD overview](/bdd/overview) for authoring styles and hybrid Rust and TypeScript suites
- [JavaScript & TypeScript API](/bdd/javascript-api) for custom `playwright-bdd` or `@cucumber/cucumber` steps
- [Running BDD tests](/bdd/running) for CLI flags, `--dry-run` and reporters
