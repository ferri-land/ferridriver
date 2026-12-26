import type { ComponentChildren, JSX } from 'preact';
import { useState } from 'preact/hooks';

import { classes } from './classes';
import { Icon, type IconName } from './icon';

type NativeProps = Omit<JSX.IntrinsicElements['button'], 'class' | 'icon' | 'title' | 'type'>;

type ButtonProps = NativeProps & {
  icon?: IconName;
  look?: 'plain' | 'primary' | 'danger' | 'quiet';
  title?: string | undefined;
  class?: string;
  children: ComponentChildren;
};

export const Button = ({ icon, look = 'plain', class: own, children, ...rest }: ButtonProps) => (
  <button type="button" class={classes('button', look, own)} {...rest}>
    {icon && <Icon name={icon} />}
    {children}
  </button>
);

type IconButtonProps = NativeProps & {
  icon: IconName;
  /** What it does. */
  title: string;
  isOn?: boolean;
};

export const IconButton = ({ icon, title, isOn, ...rest }: IconButtonProps) => (
  <button type="button" class="icon-button" title={title} aria-label={title} aria-pressed={isOn} {...rest}>
    <Icon name={icon} />
  </button>
);

type CopyButtonProps = { text: () => string; children: ComponentChildren };

const COPIED_MS = 1500;

export function CopyButton({ text, children }: CopyButtonProps) {
  const [isDone, setDone] = useState(false);
  const copy = async () => {
    await navigator.clipboard.writeText(text());
    setDone(true);
    setTimeout(() => setDone(false), COPIED_MS);
  };
  return (
    <Button icon={isDone ? 'passed' : 'copy'} onClick={copy}>
      {isDone ? 'Copied' : children}
    </Button>
  );
}
