# Pages to read

What `page.markdown()` and its like are measured by. Each page has a `<name>.facts.json`:
`facts` are what its Markdown has to state, `main.keep` and `main.drop` what has to be
and must not be in it when only the main content is asked for. `tests/corpus/score.ts`
checks them against the Markdown as a renderer reads it, so that how it is written makes
no difference: any tool can be scored.

`tests/e2e/page-content-corpus.test.ts` holds every fact on every browser.
`bun scripts/data-bench/score.ts` compares ferridriver with other tools.

| Page | From |
| --- | --- |
| `code`, `components`, `forum`, `framed`, `guide`, `hidden`, `languages`, `news`, `shop`, `spa`, `tables` | Written for this |
| `nist` | [NIST news](https://www.nist.gov/news-events/news/2024/08/nist-releases-first-3-finalized-post-quantum-encryption-standards), a work of the U.S. government, public domain |
| `weather` | [National Weather Service](https://www.weather.gov/safety/heat-index), a work of the U.S. government, public domain |
| `sqlite` | [SQLite documentation](https://www.sqlite.org/datatype3.html), public domain |
| `pep` | [PEP 318](https://peps.python.org/pep-0318/), public domain |
| `rust-book` | [The Rust Programming Language](https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html), MIT or Apache-2.0 |
| `rustdoc` | [Rust's standard library](https://doc.rust-lang.org/std/mem/fn.swap.html), MIT or Apache-2.0 |

The saved ones have their styles inline, only the rules that apply, and neither scripts
nor pictures. Add a page only when its licence lets it be passed on.

A fact is a list: its kind, then what is expected.

| Kind | Holds when |
| --- | --- |
| `heading`, level, text | A heading of that level starts with the text |
| `paragraph`, text | A paragraph is the text, no more and no less |
| `text` / `absent` | It is somewhere, or nowhere |
| `absentWord` | The same, where a digit after it makes another word |
| `lines` | Each is a line of its own |
| `order` | They come one after the other |
| `item`, depth, text, number | A list item at that depth starts with the text, and has the number |
| `task`, done, text | A task's box is ticked or not |
| `table`, rows | A table has the rows, one after the other |
| `cell`, text | A cell is the text, or contains it with a third `contains` |
| `code`, language, text | A code block has the text. The language is not asked about when `null` |
| `quote` | It is in a block quote |
| `rule` | There is a thematic break |
| `link` / `image`, text, path | The address is in full and ends in the path, or contains it with a last `partial` |
| `strong`, `em`, `del`, `codespan` | It is marked so |
