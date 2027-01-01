/**
 * What the engine calls from bundles that are put into a page only when
 * something needs them: `recorder-support` (`window.__fdDevtools`) and
 * `aria-support` (`window.__fdAria`). `build.ts` gives the engine this
 * module wherever `injectedScript.ts` imports theirs, so that the vendored
 * file stays as Playwright has it. The host loads the bundle first.
 */

import type { Highlight as DevtoolsHighlight } from '../highlight';
import type { InjectedScript } from '../injectedScript';

function bundle(name: '__fdDevtools' | '__fdAria'): any {
  const loaded = (window as any)[name];
  if (!loaded) throw new Error(`ferridriver: the bundle of window.${name} is not in this document`);
  return loaded;
}

const from = (name: '__fdDevtools' | '__fdAria', member: string) => (...args: unknown[]) => bundle(name)[member](...args);

export const asLocator = from('__fdDevtools', 'asLocator');
export const generateSelector = from('__fdDevtools', 'generateSelector');

export const Highlight = function(injected: InjectedScript): DevtoolsHighlight {
  return new (bundle('__fdDevtools').Highlight)(injected);
};

export const parseAriaSnapshot = from('__fdAria', 'parseAriaSnapshot');
export const generateAriaTree = from('__fdAria', 'generateAriaTree');
export const renderAriaTreeAsJSON = from('__fdAria', 'renderAriaTreeAsJSON');
export const renderAriaSnapshotAsYaml = from('__fdAria', 'renderAriaSnapshotAsYaml');
export const matchesExpectAriaTemplate = from('__fdAria', 'matchesExpectAriaTemplate');
export const getAllElementsMatchingExpectAriaTemplate = from('__fdAria', 'getAllElementsMatchingExpectAriaTemplate');
export const findNewElement = from('__fdAria', 'findNewElement');

/** `window.playwright` of a headed debugging session, which nothing here installs. */
export class ConsoleAPI {}
