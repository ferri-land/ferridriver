import { Icon } from './icon';

type SearchProps = {
  id?: string;
  label: string;
  hint?: string;
  /** The key that leads here. */
  shortcut?: string;
  value: string;
  onChange: (value: string) => void;
};

export const Search = ({ id, label, hint, shortcut, value, onChange }: SearchProps) => (
  <label class="search">
    <Icon name="search" />
    <input
      id={id}
      type="search"
      aria-label={label}
      placeholder={label}
      title={hint}
      value={value}
      onInput={event => onChange(event.currentTarget.value)}
    />
    {shortcut && <kbd>{shortcut}</kbd>}
  </label>
);
