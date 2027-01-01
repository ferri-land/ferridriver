/**
 * What the engine must have as the browser made it, kept before the page's
 * own scripts can replace or delete any of it. It is all that goes into a
 * document nobody has asked anything of yet, so it stays this small; the
 * engine itself comes with its first use and reads these.
 */
const page = window as any;
const bound = (name: string) => page[name]?.bind(page);
const getter = (name: string) => Object.getOwnPropertyDescriptor(page, name)?.get;

if (!('__fdNatives' in page)) Object.defineProperty(page, '__fdNatives', {
  value: {
    Node, Element, HTMLElement, Document, ShadowRoot, Map, Set, WeakMap, WeakSet, MutationObserver, DOMMatrix,
    Event, InputEvent, FocusEvent, MouseEvent, KeyboardEvent, WheelEvent, DragEvent,
    performance, Intl, Date, AbortSignal,
    Temporal: page.Temporal,
    setTimeout: bound('setTimeout'),
    clearTimeout: bound('clearTimeout'),
    setInterval: bound('setInterval'),
    clearInterval: bound('clearInterval'),
    requestAnimationFrame: bound('requestAnimationFrame'),
    cancelAnimationFrame: bound('cancelAnimationFrame'),
    requestIdleCallback: bound('requestIdleCallback'),
    cancelIdleCallback: bound('cancelIdleCallback'),
    viewportWidth: getter('innerWidth'),
    viewportHeight: getter('innerHeight'),
  },
});
