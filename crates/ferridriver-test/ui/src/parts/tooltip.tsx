import { signal } from '@preact/signals';

export type TooltipAt = { x: number; y: number; text: string };

/** What the pointer rests on, told beside it. */
export const tooltip = signal<TooltipAt | undefined>(undefined);

/** So much is left for the text on the right of the pointer. */
const ROOM = 280;

export function Tooltip() {
  const { value } = tooltip;
  if (!value) return null;
  const { x, y, text } = value;
  const side = x > innerWidth - ROOM ? { right: `${innerWidth - x}px` } : { left: `${x + 10}px` };
  return (
    <div class="tooltip" role="tooltip" style={{ top: `${y + 14}px`, ...side }}>
      {text}
    </div>
  );
}
