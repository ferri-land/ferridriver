import type { ComponentChildren } from 'preact';

import type { Verdict } from '../model';
import { classes } from './classes';
import { Icon } from './icon';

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

/** Sets the colour of a verdict for what is in it, as `--is`. */
export const verdictClass = (verdict: Verdict) => `verdict-${verdict}`;

type VerdictIconProps = { verdict: Verdict };

export const VerdictIcon = ({ verdict }: VerdictIconProps) => (
  <span class={classes('verdict', verdictClass(verdict))} title={NAMES[verdict]}>
    <Icon name={verdict} title={NAMES[verdict]} />
  </span>
);

type BadgeProps = { verdict: Verdict; children?: ComponentChildren };

export const Badge = ({ verdict, children }: BadgeProps) => (
  <span class={classes('badge', verdictClass(verdict))}>{children ?? NAMES[verdict]}</span>
);
