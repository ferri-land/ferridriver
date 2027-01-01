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

`just data-bench`, on an M5 Max that did other work too, medians of 7, whole commands with
their browser's start:

| | ferridriver | Playwright and turndown | Lightpanda | blood-browser |
| --- | --- | --- | --- | --- |
| 1 page of 20 KB, all | 115 ms | 249 ms | 90 ms | 6 ms |
| 1 page of 500 KB, all | 173 ms | 319 ms | 98 ms | 11 ms |
| 1 page of 10 MB, all | 1.5 s | 1.9 s | 0.27 s | 0.12 s |
| 100 pages of 20 KB, first | 111 ms | 279 ms | 109 ms | 9 ms |
| 100 pages of 20 KB, all | 447 ms | 542 ms | 128 ms | 34 ms |
| the same, processor time | 1.3 s | 3.1 s | 0.16 s | less than it can tell |
| the same, peak memory | 1.4 GB | 2.1 GB | 91 MB | 10 MB |
| the same with 100 ms of latency, all | 2.1 s | 2.1 s | | |

Chromium does not win against engines that draw nothing: it takes 80 ms to start, and lays
out and paints what they skip. That is also why it knows what is concealed. With 8 tabs, a
page of 20 KB takes 13 ms, of which reading it is 1.5 ms, in one command beside the
navigation and the wait. So what decides is how many tabs there are and how long the
network takes, and there Playwright with as many tabs is about as fast. Fewer tabs need
less memory: 4 read the 100 local pages in 383 ms and 1 GB, 16 in 611 ms and 2 GB.

In the page, warm, 500 KB: reading takes 18 ms and converting 2.5 ms, turndown 31 ms
without looking at what is concealed.

What the command does for this, and what each costs:

| | Gives up | Off with |
| --- | --- | --- |
| Images, media and fonts are not loaded for text | Sizes of images the page does not state | `--load-all` |
| Hosts of trackers do not resolve (Chromium) | Pages that wait for one | `--load-all` |
| Tabs are used again, in one context | Cookies of one site are there for its next page | |
| A page that has its text and asked for no data is read after two turns of its loop; any other once 100 ms go by without a change | Text a timer brings later | `--wait-for`, `--wait-until networkidle` |

In Chromium the first two are told at launch. Elsewhere, and in a browser that was running
already, each request is asked about, which costs a round trip for it.

`tests/e2e/page-content-speed.test.ts` guards the pass: it compares reading a page with
visiting its styles in the same run, and a page with one eight times as long.

## Files

`crates/ferridriver-files` reads the text of PDF, CSV, JSON and plain text, and knows
nothing of browsers. `read` does it in this process; `read_apart` runs `ferridriver read`
for it with a cleared environment, which is what the MCP server uses. That process sets
its own limits first (`limits.rs`): a thread that watches its memory and time and aborts,
and on Linux `RLIMIT_DATA` for an allocation too sudden for the thread.

PDF is read by `hayro-interpret`, whose drawing calls a device collects glyph by glyph. It
forbids `unsafe`, and of the five libraries tried it was the one that neither overflowed
its stack nor panicked on files made to hurt it.

`crates/ferridriver/src/download_folder.rs` keeps the downloads. It hooks the download
manager of every page a context opens, so one that a tab was opened for, or that starts
before any script runs, is kept like the rest.
