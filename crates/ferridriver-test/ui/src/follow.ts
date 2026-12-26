import type { ReadonlySignal } from '@preact/signals';

/**
 * Draw or compute again once one of `signals` changes, by whoever calls this. For what changes in
 * place, and raises a signal to say so.
 */
export function follow(...signals: ReadonlySignal<unknown>[]) {
  for (const signal of signals) void signal.value;
}
