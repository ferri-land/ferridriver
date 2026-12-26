import { signal } from '@preact/signals';
import type { ComponentChildren, JSX } from 'preact';
import { useState } from 'preact/hooks';
import type { Verdict } from '../model';

const PATHS = {
  passed: <path d="M3.5 8.5l3 3 6-7" />,
  failed: <path d="M4.5 4.5l7 7m0-7l-7 7" />,
  flaky: <path d="M8 3.5v5m0 3.2v.3" />,
  skipped: <path d="M4 8h8" />,
  none: <circle cx="8" cy="8" r="3" />,
  queued: <path d="M8 4.5V8l2.2 1.6M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11z" />,
  running: <path d="M8 2.5a5.5 5.5 0 1 1-5.5 5.5" />,
  play: <path d="M5 3.5v9l7-4.5z" fill="currentColor" />,
  stop: <rect x="4" y="4" width="8" height="8" rx="1" fill="currentColor" />,
  eye: <path d="M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8zM8 6.2a1.8 1.8 0 1 0 0 3.6 1.8 1.8 0 0 0 0-3.6z" />,
  open: <path d="M9 3h4v4m0-4L7.5 8.500M11 9.500V13H3V5h3.500" />,
  chevron: <path d="M6 4l4 4-4 4" />,
  gear: <path d="M3 4.500h6m3 0h1M3 11.500h1m3 0h6M10.500 3v3M5.500 10v3" />,
  search: <path d="M7 2.800a4.200 4.200 0 1 0 0 8.400 4.200 4.200 0 0 0 0-8.400zM10.200 10.200l3 3" />,
  copy: <path d="M6 6h7v7H6zM10 6V3H3v7h3" />,
  close: <path d="M4 4l8 8m0-8l-8 8" />,
  retry: <path d="M12.800 8A4.800 4.800 0 1 1 11 4.300M11.300 2v2.600H8.700" />,
  step: <path d="M3 5.500c2-2.500 7-2.500 9 1M12.500 3.500v3h-3M8 11.500h.1" />,
  clip: <path d="M11.500 7.500L7.700 11.300a2.200 2.200 0 0 1-3.100-3.100l4.500-4.500a1.500 1.500 0 0 1 2.100 2.100L6.900 10.100" />,
};

export type IconName = keyof typeof PATHS;

export const Icon = ({ name, title }: { name: IconName; title?: string }) => (
  <svg class={`icon icon-${name}`} viewBox="0 0 16 16" role={title ? 'img' : undefined} aria-label={title} aria-hidden={title ? undefined : true}>
    {PATHS[name]}
  </svg>
);

const NAMES: Record<Verdict, string> = {
  passed: 'Passed',
  failed: 'Failed',
  flaky: 'Flaky',
  skipped: 'Skipped',
  running: 'Running',
  queued: 'Waiting to run',
  none: 'Not run',
};

export const verdictName = (verdict: Verdict) => NAMES[verdict];

export const VerdictIcon = ({ verdict }: { verdict: Verdict }) => (
  <span class={`verdict verdict-${verdict}`} title={NAMES[verdict]}>
    <Icon name={verdict} title={NAMES[verdict]} />
  </span>
);

export const Badge = ({ verdict, children }: { verdict: Verdict; children?: ComponentChildren }) => (
  <span class={`badge verdict-${verdict}`}>{children ?? NAMES[verdict]}</span>
);

export const IconButton = ({ name, title, on, ...rest }: { name: IconName; title: string; on?: boolean } & Omit<JSX.IntrinsicElements['button'], 'name' | 'title'>) => (
  <button type="button" class="icon-button" title={title} aria-label={title} aria-pressed={on} {...rest}>
    <Icon name={name} />
  </button>
);

export function CopyButton({ text, children }: { text: () => string; children: ComponentChildren }) {
  const [isDone, setDone] = useState(false);
  const copy = async () => {
    await navigator.clipboard.writeText(text());
    setDone(true);
    setTimeout(() => setDone(false), 1500);
  };
  return (
    <button type="button" class="button" onClick={copy}>
      <Icon name={isDone ? 'passed' : 'copy'} />
      {isDone ? 'Copied' : children}
    </button>
  );
}

export const Empty = ({ title, children }: { title: string; children?: ComponentChildren }) => (
  <div class="empty">
    <strong>{title}</strong>
    {children}
  </div>
);

export type TabName = { id: string; title: string; count?: number; isBad?: boolean };

export const Tabs = ({ tabs, current, onSelect, children }: { tabs: TabName[]; current: string; onSelect: (id: string) => void; children?: ComponentChildren }) => {
  const onKeyDown = (event: KeyboardEvent) => {
    const by = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!by) return;
    const at = tabs.findIndex(tab => tab.id === current);
    const next = tabs[(at + by + tabs.length) % tabs.length]!;
    onSelect(next.id);
    event.preventDefault();
    event.stopPropagation();
    document.getElementById(`tab-${next.id}`)?.focus();
  };
  return (
    <div class="tabs" role="tablist" onKeyDown={onKeyDown}>
      {tabs.map(({ id, title, count, isBad }) => (
        <button type="button" role="tab" id={`tab-${id}`} key={id} aria-selected={id === current} tabIndex={id === current ? 0 : -1} onClick={() => onSelect(id)}>
          {title}
          {!!count && <span class={isBad ? 'count bad' : 'count'}>{count}</span>}
        </button>
      ))}
      {children}
    </div>
  );
};

/** What the pointer rests on, told beside it. */
export const tooltip = signal<{ x: number; y: number; text: string } | undefined>(undefined);

export const Tooltip = () => {
  const { value } = tooltip;
  if (!value) return null;
  const isRight = value.x > innerWidth - 280;
  return (
    <div class="tooltip" role="tooltip" style={{ top: `${value.y + 14}px`, ...(isRight ? { right: `${innerWidth - value.x}px` } : { left: `${value.x + 10}px` }) }}>
      {value.text}
    </div>
  );
};
