// How what a script takes and leaves crosses as text, whatever the page has
// made of `JSON` and of the `toJSON` of its prototypes.

const { parse, stringify } = JSON;
const { getOwnPropertyDescriptor, defineProperty } = Object;

const bare = [Array.prototype, Object.prototype, String.prototype];

function encode(value: unknown): string | null {
  const taken: [object, PropertyDescriptor][] = [];
  for (const prototype of bare) {
    const own = getOwnPropertyDescriptor?.(prototype, 'toJSON');
    if (own?.configurable) {
      taken.push([prototype, own]);
      delete (prototype as any).toJSON;
    }
  }
  try {
    return stringify(value) ?? null;
  } finally {
    for (const [prototype, own] of taken) defineProperty(prototype, 'toJSON', own);
  }
}

export function withWireJson<T extends object>(script: T): T {
  return Object.assign(script, { wire: { parse, encode } });
}
