import {serializeAsCallArgument} from './isomorphic/utilityScriptSerializers';

type Settle = { resolve: (value: unknown) => void; reject: (thrown: unknown) => void };

const world = globalThis as any;

// What a page calls the functions it was exposed through. The host answers
// with `resolve` or `reject`, evaluated where the call came from.
if (!world.__fd_bc) {
  let last = 0;
  const calls = new Map<number, Settle>();
  const { stringify } = JSON;

  const serialize = (value: unknown) => serializeAsCallArgument(value, (value: unknown) => ({ fallThrough: value }));
  const passed = (args: unknown[]) => {
    const each: unknown[] = ['a'];
    for (let i = 0; i < args.length; i++) {
      // As one value, so what two arguments share stays shared.
      if (typeof args[i] === 'object' || typeof args[i] === 'function') return serialize(args);
      each[i + 1] = serialize(args[i]);
    }
    return each;
  };

  const call = (name: string, args: unknown[]) => {
    const seq = ++last;
    const settled = new Promise((resolve, reject) => calls.set(seq, { resolve, reject }));
    world.__fd_binding__(stringify({ name, seq, args: passed(args) }));
    return settled;
  };
  const settle = (seq: number, how: keyof Settle, value: unknown) => {
    const waiting = calls.get(seq);
    calls.delete(seq);
    waiting?.[how](value);
  };

  world.__fd_bc = {
    call,
    add: (name: string) => { world[name] = (...args: unknown[]) => call(name, args); },
    del: (name: string) => { delete world[name]; },
    resolve: (seq: number, value: unknown) => settle(seq, 'resolve', value),
    reject: (seq: number, thrown: unknown) => settle(seq, 'reject', thrown),
  };
  Object.defineProperty(world, '__playwright__binding__controller__', {
    configurable: true,
    value: { callBinding: (name: string, ...args: unknown[]) => call(name, args) },
  });
}
