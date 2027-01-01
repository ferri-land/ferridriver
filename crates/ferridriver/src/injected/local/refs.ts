/**
 * The references a document's elements were given, `e12` in its views and in the
 * accessibility snapshots alike, so that no two elements ever share one.
 */
export interface Refs {
  /** The last number given. */
  last: number;
  given: Map<string, Element>;
}

export function refs(): Refs {
  const page = window as any;
  if (!(page.__fdRefs instanceof Object))
    Object.defineProperty(page, '__fdRefs', { value: { last: 0, given: new Map() } satisfies Refs });
  return page.__fdRefs;
}

export const nextRef = () => ++refs().last;
