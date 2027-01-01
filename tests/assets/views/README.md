# Pages to be shown to an agent

What `page.snapshotForAI()` and the tools that show a page are held to. Each page has a
`<name>.facts.json`; `tests/e2e/page-view-corpus.test.ts` checks it in every browser, in the
whole view, in a view of `body`, and with every part of a view that was cut.

- `shows`: what a person sees there, as the view puts it.
- `hides`: what is not seen, or would be noise.
- `once`: what must not be said twice.
- `refs`: what has to have a reference, which has to find its element.

`inner`, `deepest` and `other` are in the frames of `frames`. What a browser cannot do is in
`docs/backend-quirks.md` under "The view of a page".
