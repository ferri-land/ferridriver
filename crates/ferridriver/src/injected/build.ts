#!/usr/bin/env bun
/**
 * Bundle the injected script into a single minified IIFE for browser injection.
 * Output: dist/engine.min.js
 *
 * `inlineCssPlugin` resolves Playwright-style `'./foo.css?inline'`
 * imports as default-exported strings of the file's contents (matches
 * Vite's `?inline` semantics). This lets us keep Playwright's injected/*
 * sources verbatim — `highlight.ts` has `import css from
 * './highlight.css?inline'` and we don't have to rewrite that to a
 * separate `highlightCss.ts` shim.
 */

import { build, replaceImports, replaceText } from './bundle';

// A page's own scripts may replace or delete any of these before the engine comes. It takes
// them as `natives.min.js` kept them, or as they are where that does not go ahead of the page.
const kept = ['Node', 'Element', 'HTMLElement', 'Document', 'ShadowRoot', 'Map', 'Set', 'WeakMap', 'WeakSet', 'MutationObserver', 'DOMMatrix', 'Event', 'InputEvent', 'FocusEvent', 'MouseEvent', 'KeyboardEvent', 'WheelEvent', 'DragEvent'];
const onDemand = replaceImports('/injectedScript.ts', [
  './ariaSnapshot', './consoleApi', './highlight', './selectorGenerator',
  '@isomorphic/ariaSnapshot', '@isomorphic/ariaSnapshotRenderer', '@isomorphic/locatorGenerators',
], './local/onDemand.ts');
await build('./index.ts', './dist/engine.min.js', output => `(function(){if(window.__fd instanceof Object&&window.__fd.selOne)return;const {${kept.join(',')}}=window.__fdNatives??globalThis;${output}})()`, [onDemand]);
await build('./local/natives.ts', './dist/natives.min.js', output => output);
await build('./local/inFlight.ts', './dist/in-flight.min.js', output => output);
await build('./recorderSupport.ts', './dist/recorder-support.min.js', output => output);
await build('./mcpSupport.ts', './dist/mcp-support.min.js', output => output);
await build('./pageContent.ts', './dist/page-content.min.js', output => output);
await build('./pageView.ts', './dist/page-view.min.js', output => output);
await build('./webSocketMockEntry.ts', './dist/websocket-mock.min.js', output => output);
await build('./clockEntry.ts', './dist/clock.min.js', output => output);
await build('./webAuthnEntry.ts', './dist/webauthn.min.js', output => output);
// The references of a snapshot are counted with those of the page's views.
const counted = replaceText('/injected/ariaSnapshot.ts', {
  'let lastRef = 0;': "import { nextRef } from './local/refs';",
  '(++lastRef)': 'nextRef()',
});
await build('./ariaSupport.ts', './dist/aria-support.min.js', output => output, [counted]);
// An expression: the caller needs the class, and a page must not find it
// on its globals afterwards.
await build('./storageEntry.ts', './dist/storage.min.js', output => `(function(){var __fdStorageScript;${output};return __fdStorageScript})()`);

await build('./bindingController.ts', './dist/binding-controller.min.js', output => output);
await build('./utilityScriptEntry.ts', './dist/utility-script.min.js', output => output);
