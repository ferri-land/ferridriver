// How the page shows the tests, which both pages let one choose.

import type { ComponentChildren } from 'preact';

import type { Option } from '../parts/choice';
import type { Sort } from '../tree';
import type { Theme } from './browse';

export const SORTS: Option<Sort>[] = [
  { value: 'order', title: 'As written' },
  { value: 'failed', title: 'Failed first' },
  { value: 'slowest', title: 'Slowest first' },
  { value: 'name', title: 'By name' },
];

export const THEMES: Option<Theme>[] = [
  { value: 'system', title: 'As the system' },
  { value: 'light', title: 'Light' },
  { value: 'dark', title: 'Dark' },
];

type SettingProps = { name: string; children: ComponentChildren };

/** A setting in a menu, whose control says its name too. */
export const Setting = ({ name, children }: SettingProps) => (
  <div class="setting">
    <span aria-hidden="true">{name}</span>
    {children}
  </div>
);
