import type { ComponentChildren } from 'preact';
import { useId, useRef } from 'preact/hooks';

import { Button } from './button';
import { classes } from './classes';
import { Icon, type IconName } from './icon';

type MenuProps = {
  /** What the button says. */
  label: string;
  /** What the menu is called, if the button says something else. */
  name?: string;
  icon?: IconName;
  look?: 'plain' | 'quiet';
  /** Whether something in it is not as it was. */
  isChanged?: boolean;
  /** Whether the button shows that there is a list below it. */
  isList?: boolean;
  children: ComponentChildren;
};

const GAP = 4;

/** A button, and what opens below it. */
export function Menu({ label, name = label, icon, look, isChanged = false, isList = false, children }: MenuProps) {
  const id = useId();
  const button = useRef<HTMLSpanElement>(null);
  const menu = useRef<HTMLFieldSetElement>(null);
  const place = () => {
    const { left, right, bottom } = button.current!.getBoundingClientRect();
    const isAtRight = left > innerWidth / 2;
    Object.assign(menu.current!.style, {
      top: `${bottom + GAP}px`,
      left: isAtRight ? 'auto' : `${left}px`,
      right: isAtRight ? `${innerWidth - right}px` : 'auto',
    });
  };
  return (
    <span ref={button} class={classes('menu-button', isList && 'list', isChanged && 'changed')}>
      <Button {...(icon && { icon })} {...(look && { look })} popovertarget={id} onClick={place}>
        <span class="menu-label">{label}</span>
        {isList && <Icon name="down" />}
      </Button>
      <fieldset id={id} ref={menu} popover="auto" class="menu" aria-label={name}>
        {children}
      </fieldset>
    </span>
  );
}
