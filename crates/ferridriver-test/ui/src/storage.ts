// What outlives the page. A browser can refuse to store anything, and then nothing does.

import { effect, type Signal } from '@preact/signals';

const PREFIX = 'ferridriver.';

export function stored(name: string): unknown {
  try {
    return JSON.parse(localStorage.getItem(PREFIX + name) ?? 'null');
  } catch {
    return null;
  }
}

export function store(name: string, value: unknown) {
  try {
    localStorage.setItem(PREFIX + name, JSON.stringify(value));
  } catch {
    // It holds for as long as the page is open.
  }
}

/** Have `setting` be what it was when the page was last open. */
export function keep<Value>(name: string, setting: Signal<Value>): Signal<Value> {
  const known = stored(name);
  if (known !== null) setting.value = known as Value;
  let isFirst = true;
  effect(() => {
    const { value } = setting;
    if (!isFirst) store(name, value);
    isFirst = false;
  });
  return setting;
}
