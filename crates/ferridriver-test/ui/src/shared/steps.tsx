import { useState } from 'preact/hooks';

import type { Result, Step, Verdict } from '../model';
import { Bar } from '../parts/bar';
import { classes } from '../parts/classes';
import { Empty } from '../parts/empty';
import { Icon } from '../parts/icon';
import { Search } from '../parts/search';
import { VerdictIcon } from '../parts/verdict';
import { Message } from './errors';
import { duration } from './format';
import { type OpenLocation, Place } from './place';

export function verdictOfStep(step: Step): Verdict {
  if (step.duration < 0) return 'running';
  if (step.error) return 'failed';
  return step.skipped ? 'skipped' : 'passed';
}

/** When all the steps ran, which the bar of each is placed in. */
type Period = { from: number; span: number };

const endOf = (steps: Step[]): number =>
  steps.reduce((end, step) => Math.max(end, step.startTime + step.duration, endOf(step.steps)), 0);

function periodOf(steps: Step[]): Period {
  const from = steps.reduce((least, step) => Math.min(least, step.startTime), Number.POSITIVE_INFINITY);
  return { from, span: Math.max(1, endOf(steps) - from) };
}

const matches = (step: Step, text: string): boolean =>
  `${step.title} ${step.subtitle ?? ''}`.toLowerCase().includes(text) || step.steps.some(inner => matches(inner, text));

type StepListProps = {
  steps: Step[];
  period: Period;
  /** What the steps on show have in them, in lower case. */
  text: string;
  open: OpenLocation | undefined;
  /** Another each time that a step changed, which it does in place. */
  version: number;
};

const StepList = ({ steps, text, ...rest }: StepListProps) => (
  <ol class="steps">
    {steps
      .filter(step => !text || matches(step, text))
      .map(step => (
        <StepItem key={step.id} step={step} text={text} {...rest} />
      ))}
  </ol>
);

type StepItemProps = Omit<StepListProps, 'steps'> & { step: Step };

function StepItem({ step, period, text, open, version }: StepItemProps) {
  const [isOpened, setOpened] = useState(!!step.error);
  const isOpen = isOpened || !!text;
  const verdict = verdictOfStep(step);
  const hasMore = !!step.steps.length || !!step.snippet;
  // The innermost step that failed says why.
  const isCause = !!step.error && !step.steps.some(inner => inner.error);
  return (
    <li>
      <div class={classes('step', verdict)}>
        <button
          type="button"
          class="twist"
          disabled={!hasMore}
          aria-expanded={isOpen}
          aria-label="Inner steps"
          onClick={() => setOpened(!isOpened)}
        >
          {hasMore && <Icon name="chevron" />}
        </button>
        <VerdictIcon verdict={verdict} />
        <span class="step-title">
          {step.title}
          {step.subtitle && <code>{step.subtitle}</code>}
          {step.hasAttachments && <Icon name="clip" title="Has attachments" />}
        </span>
        {step.location && <Place location={step.location} open={open} />}
        <Bar
          from={(step.startTime - period.from) / period.span}
          share={Math.max(0, step.duration) / period.span}
          tone="step-bar"
        />
        <span class="step-time">{duration(step.duration)}</span>
      </div>
      {isOpen && isCause && (
        <div class="step-error">
          <Message text={step.error!} />
        </div>
      )}
      {isOpened && step.snippet && <pre class="step-source">{step.snippet}</pre>}
      {isOpen && !!step.steps.length && (
        <StepList steps={step.steps} period={period} text={text} open={open} version={version} />
      )}
    </li>
  );
}

type StepsProps = { result: Result; open?: OpenLocation | undefined; version: number };

export function Steps({ result: { steps }, open, version }: StepsProps) {
  const [text, setText] = useState('');
  if (!steps.length) return <Empty title="No steps">This result has none to show.</Empty>;
  return (
    <div class="pane">
      <Search label="Filter steps" value={text} onChange={setText} />
      <StepList steps={steps} period={periodOf(steps)} text={text.trim().toLowerCase()} open={open} version={version} />
    </div>
  );
}
