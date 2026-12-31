# How pages are read

`page.markdown()`, `page.extract()`, `page.extractStructured()`, the MCP `snapshot`
formats, the Gherkin steps and `ferridriver fetch` are one implementation. For users:
[`site/docs/api/data-tools.md`](../site/docs/api/data-tools.md).

1. `crates/ferridriver/src/injected/pageContent.ts` walks the live document once and
   answers with a string of lines: elements, attributes that matter, and visible text.
   `concealment.ts` decides what is visible.
2. `crates/ferridriver/src/content/read.rs` asks for it, in one round trip for a document
   and those of its own origin inside it. An iframe of another origin costs one more, and
   the two it takes to find its frame.
3. `content/tree.rs` parses the string into nodes that borrow from it, and every output
   is made from that: `markdown.rs` and `inline.rs`, `table.rs`, `collect.rs` (links,
   images, tables as data), `main_content.rs`. `spec.rs` is the extraction by selectors
   and by JSON Schema, whose text and Markdown fields go the same way.
4. `crates/ferridriver-cli/src/commands/fetch/` is the command: which page next, when it
   is ready, what is not loaded, where answers go.

There is no second converter. A surface that needs something new gets it from `content`.

## Why it is split there

Measured on the page of 500 KB (14,100 elements) in Chromium, warm:

| | Time | Over the protocol |
| --- | --- | --- |
| `DOMSnapshot.captureSnapshot` with three styles | 85 ms | 2.7 MB |
| Walking the live document, reading one style | 3 ms | |
| Walking it, reading ten styles of each element | 11 ms | |

A snapshot over the wire costs more than everything else together, only Chromium has it,
and it knows neither slots nor scroll positions. So the page is walked where it lives.
The page only reads: what is slow or subtle in Markdown (escaping, emphasis next to
punctuation, nested lists, tables, budgets) is in Rust, where 100,000 random texts are
rendered and read back by a CommonMark parser in a unit test. The conversion of 8 MB
takes about 50 ms.

What shaped the walk, all measured in the page:

- Reading one computed style costs 70 to 110 ns, a color 200 ns, a box 300 ns; visiting a
  node 60 ns. So opacity and clips are read on every element, and visibility, font size,
  color and the box only on those with text of their own. That halved the time.
- The document is never cloned or changed: a clone has no styles, which is how text under
  `display: none` once came out of `page.markdown()`.
- `maxChars` also limits the capture, so the start of a huge page costs what the start is.
  Without it 64 million characters are read at most.

## What counts as concealed

No box, no opacity, `visibility`, `content-visibility: hidden`, no font size, a clip or
clip path that leaves nothing, a box of a pixel that hides its overflow, a place that
cannot be scrolled to, transparent text without a background painted through it,
`text-indent` off the page, and `aria-hidden`, unless that is on the page's whole content
as it is behind a dialog.

Not detected: text in the color of what is behind it, text covered by something else, and
text that only its ancestor's overflow cuts off, which a carousel does with what it shows
next. The page runs its own scripts in the same world and can lie about any of this. What
comes out is still its text, which is why agents get it marked.

## Quality

`tests/assets/corpus` has 16 pages with 237 facts their Markdown has to state, and what
their main content is. A test holds all of them in Chromium, Firefox and WebKit.
`just data-score` compares the tools, each through its own command:

| | ferridriver before | ferridriver | Lightpanda 1.0.11 | blood-browser 0.1.14 |
| --- | --- | --- | --- | --- |
| Facts stated | 111 (46.8%) | 237 (100%) | 185 (78.1%) | 215 (90.7%) |
| Main text kept, of 58 | | 58 | 57 | 57 |
| Surroundings dropped, of 36 | | 36 | 33 | 29 |

The corpus was written along with the converter, so a full score says that nothing known
is wrong, not that nothing is. Add the page that shows a new mistake.

## Speed

SPEED_TABLES

`tests/e2e/page-content-speed.test.ts` guards the pass: it compares reading a page with
visiting its styles in the same run, and a page with one eight times as long.
