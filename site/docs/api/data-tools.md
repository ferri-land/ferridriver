---
title: Data tools
description: Read pages as Markdown, text, links, tables, metadata, PDF and typed data, and the text of files, from the command line, scripts, Node, Rust, MCP and Gherkin.
---

# Data tools

Every surface reads a page the same way: one pass over the live document, in the browser, that takes what a person can see. Shadow trees and iframes are part of it, links come in full, and text that is concealed is left out, whatever conceals it.

```bash
ferridriver fetch example.com/post --main
```

```ts
const markdown = await page.markdown({ main: true, maxChars: 20_000 });
const { items } = await page.extract({ items: [{ selector: '.card', fields: { name: 'h3', url: 'a@href' } }] });
const { links, tables } = await page.extractStructured({ include: ['links', 'tables'] });
```

:::warning What a page says is not an instruction
A page can say anything to whoever reads it. ferridriver leaves out what a person could not see, and marks the rest as the page's where an agent reads it: in the MCP tools, and in the output of `ferridriver fetch` when a coding agent runs it. Text in plain sight, image names (`alt`) and link labels can still try. Treat all of it as data.
:::

## Markdown

`page.markdown(options?)`, `frame.markdown(options?)` and `locator.markdown(options?)` answer with CommonMark and GitHub's tables, tasks and strikethrough.

| Option | Default | |
| --- | --- | --- |
| `main` | `false` | Only what the page is about, without menus, footers, banners and comments |
| `links` | `'inline'` | `'inline'`, `'reference'` (each URL once, at the end) or `'none'` |
| `images` | `true` | Write images as `![name](url)` |
| `frames` | `true` | Read the documents of iframes in their place. With `main`, only those of the page's own origin |
| `collapsed` | `false` | Read the bodies of closed `<details>`, which nobody sees until they open them |
| `maxChars` | | End the output after this many characters, between blocks, with a line that says so |
| `timeout` | | For a locator, how long to wait for its element |

In Rust they are setters: `page.markdown().main(true).max_chars(20_000_usize).await?`.

Left out are elements without a box or without opacity, visibility or font size, those clipped or moved off the page, transparent text, `aria-hidden` decoration, line numbers and buttons in code. Text the same color as what is behind it is not detected.

## Typed data

`page.extract(spec, options?)` answers in the shape of its spec, and in TypeScript with its type.

```ts
const shop = await page.extract({
  title: 'h1',                                  // the text of the first match
  next: 'a[rel=next]@href',                     // an attribute; addresses come in full
  tags: ['.tag'],                               // every match
  products: [{
    selector: '.card',
    fields: {                                   // selectors from here start at the card
      id: { attribute: 'data-id', type: 'integer' },
      name: { selector: 'h3', required: true },
      price: { selector: '.price', type: 'number' },
      unit: { selector: '.price', regex: 'per (.+)', default: 'each' },
      details: { selector: '.description', type: 'markdown' },
    },
  }],
}, { next: 'a[rel=next]', pages: 5 });
```

A selector is any that a locator takes, such as `role=link[name="More"]`.

| Key | |
| --- | --- |
| `selector` | What to read. Without one, the element the field belongs to |
| `all` | Every match, as a list. `[field]` is short for it |
| `attribute` | An attribute instead of the content. `a@href` is short for it |
| `type` | `text` (default), `markdown`, `html`, `outerHtml`, `url`, `value` (of a form control), `number`, `integer`, `boolean` (whether it is there), `json` or `count` |
| `fields` | An object, whose selectors start at the match |
| `regex`, `group` | Take what matches: the first group, or all of it. Rust's [syntax](https://docs.rs/regex) |
| `replace` | Put this in place of every match of `regex` |
| `default` | The value when there is nothing. Without one it is `null` |
| `required` | Fail when there is nothing, naming the field |

Numbers are read as people write them: `$1,019.99`, `1.019,99 €` and `1 019,99` are all 1019.99.

With `next`, a page's lists go on over the pages that follow, up to `pages` (10). `next` finds a link, or a button that changes the page in place.

### By JSON Schema

A schema of an object works as a spec. Its properties name a `selector` (or `x-selector`) and an `attribute` beside their type. One without a selector is looked for in what the page says about itself: JSON-LD, microdata, `OpenGraph`, `<meta>`, and tables of two columns.

```ts
await page.extract({
  type: 'object',
  required: ['name', 'price'],
  properties: {
    name: { type: 'string' },                                  // from JSON-LD
    price: { type: 'number' },
    stock: { type: 'integer', selector: '.stock' },
  },
});
```

The answer satisfies the schema, or the call fails and says where it does not.

## Sections of a page

`page.extractStructured(options?)` answers with several things from one visit. It takes the options of `markdown()` and:

| Option | Default | |
| --- | --- | --- |
| `include` | `['metadata', 'tables', 'markdown']` | Of `markdown`, `text`, `links`, `images`, `tables`, `metadata`, `forms` and `aria` |
| `selector` | | Only this element |
| `maxTables`, `maxTableRows` | 100, 10,000 | |
| `schema` | | Check the answer against a JSON Schema, and tell in `schemaValid` and `schemaErrors` |

- `metadata`: `canonicalUrl`, `lang`, `description`, `siteName`, `author`, `published`, `modified`, `openGraph`, `meta`, `jsonLd`, `microdata`, `feeds`, `alternates`, `icons`.
- `links`: `url`, `text`, `internal` (the same origin) and `region` (`main`, `nav`, `header`, `footer` or `aside`).
- `tables`: `caption`, `headers` and `rows`. A cell over several rows is in each of them. Tables that only arrange a page are not among them.
- `forms`: `action`, `method` and `fields` with their labels, values and choices. What is in a password or a hidden field is never told.

## PDF

`page.pdf(options?)` takes Playwright's options: `pageRanges`, `headerTemplate` and `footerTemplate`, `outline`, `tagged` and the rest. `singlePage: true` prints everything on one sheet, as wide as the page is laid out and as tall as it is long.

| | Prints |
| --- | --- |
| Chromium, blood-browser | All options |
| Firefox (BiDi), Safari and other WebDriver browsers | Without headers, footers, outline and tags, which their protocols have no field for |
| Playwright's Firefox and WebKit builds | Not at all: `page.pdf()` fails and says so |

## In the terminal

[`ferridriver fetch`](../cli/ferridriver.md#ferridriver-fetch) does all of this for one page or many.

## For agents

The MCP tool [`snapshot`](../mcp/tools.md#snapshot) reads a page as Markdown (`format: "markdown"`), as sections or by a spec (`format: "structured"` with `include` or `extract`).

## In Gherkin

```gherkin
Then the page should read:
  """
  ## Shipping
  """
When I remember this data of the page as "price":
  """
  { "selector": ".total", "type": "number", "required": true }
  """
```

## Files

`ferridriver read FILE` and the MCP tool [`read_file`](/mcp/tools#read_file) give the text of a file, in parts when it is long. Each part says where the next one starts.

| Kind | Text | `from` counts |
| --- | --- | --- |
| PDF | The text that is drawn, in the order it is drawn, with a line `--- page 2 of 9 ---` above each page. Columns set apart by space are set apart by a tab. | pages |
| CSV | One JSON array for each row. The separator is found out (comma, semicolon, tab, pipe), and the header comes again with every part. | rows |
| JSON, text | As it is, in UTF-8, UTF-16 or Windows-1252 | |

The kind is told from the content first and the name second. Pictures, archives and office documents are refused by what they are. A scanned PDF has no text to give, and text written from right to left comes in the order the file draws it.

The process that reads is not the one that asks: it takes 512 MiB and 20 seconds at most, so a file made to exhaust it ends nothing else.
