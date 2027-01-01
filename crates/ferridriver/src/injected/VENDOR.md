# Vendored from Playwright

The selector engine, actionability checks, role/aria computation and the
clock live here as **verbatim copies of Playwright's sources**. They are
not a fork: a file listed as vendored below must stay byte-identical to
its upstream counterpart, so a re-sync is `cp`, never a merge.

Anything ferridriver adds or has to keep alive after upstream deletes it
goes in `local/`, imported by name. If you find yourself editing a
vendored file, put the change in `local/` instead — or, when the change
belongs upstream, send it there.

## Current revision

| | |
|---|---|
| upstream | `microsoft/playwright` |
| version | 1.67.0-next |
| commit | `3e38e4b30` |
| synced | 2026-12-23 |

## Re-sync recipe

```bash
# 1. refresh the clone (kept at ~/Workspace/playwright)
git -C ~/Workspace/playwright fetch --all && git -C ~/Workspace/playwright checkout <rev>

# 2. copy the vendored files
cd crates/ferridriver/src/injected
for f in domUtils highlight injectedScript layoutSelectorUtils roleSelectorEngine \
         roleUtils selectorEngine selectorEvaluator selectorGenerator selectorUtils \
         utilityScript webSocketMock xpathSelectorEngine ariaSnapshot \
         ariaSnapshotDistiller clock consoleApi webAuthn storageScript; do
  cp ~/Workspace/playwright/packages/injected/src/$f.ts $f.ts
done
for f in ariaSnapshot ariaSnapshotRenderer cssParser cssTokenizer istanbulCoverage \
         locatorGenerators locatorParser locatorUtils selectorParser stringUtils \
         typedArrays utilityScriptSerializers; do
  cp ~/Workspace/playwright/packages/isomorphic/$f.ts isomorphic/$f.ts
done
cp ~/Workspace/playwright/packages/injected/src/highlight.css highlight.css

# 3. type-check against the baseline, rebuild, then run the browser suite
bun check
bun build.ts
./target/debug/ferridriver test tests/e2e/locators.test.ts tests/e2e/handles.test.ts \
                                tests/e2e/actions.test.ts tests/e2e/expect.test.ts
```

`build.ts` emits every bundle under `dist/`; those are build output, and
the Rust side `include_str!`s them.

## Vendored files

`packages/injected/src/` → here: `ariaSnapshot.ts`,
`ariaSnapshotDistiller.ts`, `clock.ts`, `consoleApi.ts`, `domUtils.ts`,
`highlight.ts`, `highlight.css`, `injectedScript.ts`,
`layoutSelectorUtils.ts`, `roleSelectorEngine.ts`, `roleUtils.ts`,
`selectorEngine.ts`, `selectorEvaluator.ts`, `selectorGenerator.ts`,
`selectorUtils.ts`, `storageScript.ts`, `utilityScript.ts`, `webAuthn.ts`,
`webSocketMock.ts`, `xpathSelectorEngine.ts`.

`packages/isomorphic/` → `isomorphic/`: `ariaSnapshot.ts`,
`ariaSnapshotRenderer.ts`, `cssParser.ts`, `cssTokenizer.ts`,
`istanbulCoverage.ts`, `locatorGenerators.ts`, `locatorParser.ts`,
`locatorUtils.ts`, `selectorParser.ts`, `stringUtils.ts`,
`typedArrays.ts`, `utilityScriptSerializers.ts`.

## ferridriver's own

Entry points and support bundles, all built by `build.ts`: `index.ts`
(the `window.__fd` surface the Rust side calls), `ariaSupport.ts`,
`pageView.ts`, `mcpSupport.ts`, `recorderSupport.ts`, `clockEntry.ts`,
`webAuthnEntry.ts`, `webSocketMockEntry.ts`, `storageEntry.ts`, `snapshotter_injected.js`, `isomorphic/yaml.ts`,
`stubs/`.

`local/` holds what vendored files need and upstream does not have:

- `onDemand.ts` stands in, at build time, for the modules
  `injectedScript.ts` imports and the engine seldom uses: highlights,
  selector generation, locator text, aria snapshots and the console API.
  They make a third of it. `build.ts` lists them, so a re-sync keeps the
  engine small, and a test bounds its size. The host loads the bundle that
  has them (`recorder-support`, `aria-support`) before it calls one.
- `refs.ts` numbers the references of a document's elements. `build.ts` has
  `ariaSnapshot.ts` count with it, so that no two elements share one.
- `inFlight.ts` counts a page's requests for classic WebDriver, whose
  protocol does not tell of them.
- `natives.ts` is what goes into every document ahead of the page's
  scripts, where the browser does that for nothing. The engine takes the
  constructors, timers and getters it works with from there.

`stubs/structs.ts` stands in for `@protocol/structs`, the only
`@protocol` module a vendored file still imports (`injectedScript.ts`
takes `ExpectedTextValue`, `Point` and `Rect` from it).

## Deltas carried inside vendored files

None. These API changes landed in ferridriver's own files instead when
upstream made them:

- 1.65 threads a `frameVisible` argument through `elementState` and
  `checkElementStates`: an element inside a hidden iframe is hidden.
  Playwright computes it host-side while resolving frame hops;
  `index.ts::frameVisible` walks the element's `frameElement` chain,
  which covers same-origin frames and takes a cross-origin ancestor as
  visible.
- 1.65 replaced `addHighlight`/`removeHighlight` with a declarative
  `setHighlights([...])`. `index.ts` exposes it as `__fd.setHighlights`,
  and `Page`'s highlight controller re-applies each frame's set the way
  `server/highlightController.ts` does. `recorderSupport.ts` shims the
  same method onto its own `Highlight`.

- `getElementAccessibleName` returns a composite `AccessibleName` since
  1.63; callers that want the string use `getElementAccessibleNameText`,
  and `getElementAccessibleDescription(...).text` likewise. `index.ts`
  exposes the text form as `__fd.getAccessibleName`, because the Rust
  side reads a string.
- `InjectedScriptOptions` gained `frameSeq`, which the renderer turns
  into the `f<seq>e<n>` ref prefix. Playwright builds its injected
  options per frame; ferridriver injects one script per page, so
  `index.ts` passes `0` and the host prefixes a child frame's refs when
  it splices the frame's render (`locator.rs::aria_stitch_frame`).
- Snapshot rendering split into `renderAriaTreeAsJSON` (tree → JSON) and
  `renderAriaSnapshotAsYaml` (JSON → YAML). `__fd.ariaSnapshotFrame`
  runs both, because the Rust side stitches iframes as text.
