// Ways to choose: one of a few beside each other, one of a list, or yes and no.

import type { ComponentChildren } from 'preact';

import type { Verdict } from '../model';
import { VerdictIcon } from './verdict';

export type Option<Value extends string> = {
  value: Value;
  title: string;
  hint?: string;
  verdict?: Verdict;
};

type ChoiceProps<Value extends string> = {
  label: string;
  value: Value;
  options: readonly Option<Value>[];
  onChange: (value: Value) => void;
};

export const Segments = <Value extends string>({ label, value, options, onChange }: ChoiceProps<Value>) => (
  <fieldset class="segments" aria-label={label}>
    {options.map(option => (
      <button
        type="button"
        key={option.value}
        aria-pressed={option.value === value}
        title={option.hint}
        onClick={() => onChange(option.value)}
      >
        {option.verdict && <VerdictIcon verdict={option.verdict} />}
        {option.title}
      </button>
    ))}
  </fieldset>
);

export const Select = <Value extends string>({ label, value, options, onChange }: ChoiceProps<Value>) => (
  <select aria-label={label} value={value} onChange={event => onChange(event.currentTarget.value as Value)}>
    {options.map(option => (
      <option key={option.value} value={option.value}>
        {option.title}
      </option>
    ))}
  </select>
);

type CheckboxProps = {
  isOn: boolean;
  onChange: (isOn: boolean) => void;
  hint?: string;
  children: ComponentChildren;
};

export const Checkbox = ({ isOn, onChange, hint, children }: CheckboxProps) => (
  <label title={hint}>
    <input type="checkbox" checked={isOn} onChange={event => onChange(event.currentTarget.checked)} />
    {children}
  </label>
);
