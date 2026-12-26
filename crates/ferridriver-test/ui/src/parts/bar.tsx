import type { CSSProperties } from 'preact';

const percent = (share: number) => `${100 * share}%`;

/** Where something is in what holds it, as shares of its width. */
export const placed = (from: number, share: number): CSSProperties => ({
  left: percent(from),
  width: percent(share),
});

type BarProps = { from?: number; share: number; tone?: string };

/** A bar in a line that stands for the whole. */
export const Bar = ({ from = 0, share, tone = '' }: BarProps) => (
  <span class="track">
    <span class={`bar ${tone}`} style={placed(from, share)} />
  </span>
);

export type Portion = { name: string; tone: string; share: number };

type StackedBarProps = { label: string; portions: Portion[] };

/** Several bars, one after the other. */
export const StackedBar = ({ label, portions }: StackedBarProps) => (
  <span class="phases" role="img" aria-label={label}>
    {portions.map(({ name, tone, share }) => (
      <span key={name} class={tone} style={{ width: percent(share) }} />
    ))}
  </span>
);
