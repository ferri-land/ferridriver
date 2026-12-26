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
  eye: (
    <path d="M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8zM8 6.2a1.8 1.8 0 1 0 0 3.6 1.8 1.8 0 0 0 0-3.6z" />
  ),
  open: <path d="M9 3h4v4m0-4L7.5 8.500M11 9.500V13H3V5h3.500" />,
  chevron: <path d="M6 4l4 4-4 4" />,
  down: <path d="M4 6l4 4 4-4" />,
  gear: <path d="M3 4.500h6m3 0h1M3 11.500h1m3 0h6M10.500 3v3M5.500 10v3" />,
  search: <path d="M7 2.800a4.200 4.200 0 1 0 0 8.400 4.200 4.200 0 0 0 0-8.400zM10.200 10.200l3 3" />,
  copy: <path d="M6 6h7v7H6zM10 6V3H3v7h3" />,
  close: <path d="M4 4l8 8m0-8l-8 8" />,
  retry: <path d="M12.800 8A4.800 4.800 0 1 1 11 4.300M11.300 2v2.600H8.700" />,
  step: <path d="M3 5.500c2-2.500 7-2.500 9 1M12.500 3.500v3h-3M8 11.500h.1" />,
  clip: (
    <path d="M11.500 7.500L7.700 11.300a2.200 2.200 0 0 1-3.100-3.100l4.500-4.500a1.500 1.500 0 0 1 2.100 2.100L6.900 10.100" />
  ),
};

export type IconName = keyof typeof PATHS;

type IconProps = {
  name: IconName;
  /** What it says, if nothing beside it does. */
  title?: string;
};

export const Icon = ({ name, title }: IconProps) => (
  <svg
    class={`icon icon-${name}`}
    viewBox="0 0 16 16"
    role={title ? 'img' : undefined}
    aria-label={title}
    aria-hidden={title ? undefined : true}
  >
    {PATHS[name]}
  </svg>
);
