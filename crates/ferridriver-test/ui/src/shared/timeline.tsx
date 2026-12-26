import { useMemo } from 'preact/hooks';

import { type Attempt, fullTitle, lanesOf, type Result, type Test, verdictOf } from '../model';
import { placed } from '../parts/bar';
import { classes } from '../parts/classes';
import { Empty } from '../parts/empty';
import { tooltip } from '../parts/tooltip';
import { verdictClass } from '../parts/verdict';
import { duration, plural, tick, ticksOf } from './format';

type OnSelect = (test: Test, result: Result) => void;

/** The time that the whole run took, which everything is placed in. */
type Period = { from: number; span: number };

const hideTooltip = () => {
  tooltip.value = undefined;
};

type AttemptButtonProps = { attempt: Attempt; period: Period; onSelect: OnSelect };

function AttemptButton({ attempt: { test, result }, period, onSelect }: AttemptButtonProps) {
  const start = result.startTime - period.from;
  const times = [duration(result.duration), `from ${duration(start)}`, result.retry && `retry ${result.retry}`];
  const text = `${fullTitle(test)}\n${times.filter(Boolean).join(', ')}`;
  return (
    <button
      type="button"
      class={classes('span', verdictClass(verdictOf({ ...test, results: [result] })))}
      aria-label={text}
      style={placed(start / period.span, result.duration / period.span)}
      onPointerMove={({ clientX, clientY }) => {
        tooltip.value = { x: clientX, y: clientY, text };
      }}
      onPointerLeave={hideTooltip}
      onClick={() => {
        hideTooltip();
        onSelect(test, result);
      }}
    />
  );
}

type LaneProps = { name: string; attempts: Attempt[]; period: Period; onSelect: OnSelect };

function Lane({ name, attempts, period, onSelect }: LaneProps) {
  const busy = attempts.reduce((sum, { result }) => sum + result.duration, 0) / period.span;
  return (
    <div class="lane">
      <div class="lane-name">
        {name}
        <small>
          {plural(attempts.length, 'test')}, {Math.min(100, Math.round(100 * busy))}% busy
        </small>
      </div>
      <div class="lane-track">
        {attempts.map(attempt => (
          <AttemptButton key={attempt.result.id} attempt={attempt} period={period} onSelect={onSelect} />
        ))}
      </div>
    </div>
  );
}

type TimelineProps = { tests: Test[]; onSelect: OnSelect };

/** What each worker ran, and when. */
export function Timeline({ tests, onSelect }: TimelineProps) {
  const lanes = useMemo(() => lanesOf(tests), [tests]);
  const all = lanes.flat().map(({ result }) => result);
  if (!all.length) return <Empty title="Nothing has run yet">Run some tests to see how the workers shared them.</Empty>;
  const from = all.reduce((least, { startTime }) => Math.min(least, startTime), Number.POSITIVE_INFINITY);
  const to = all.reduce((most, { startTime, duration }) => Math.max(most, startTime + duration), 0);
  const period = { from, span: Math.max(1, to - from) };
  return (
    <div class="board timeline">
      <div class="ticks">
        {ticksOf(period.span).map(time => (
          <span key={time} style={{ left: placed(time / period.span, 0).left }}>
            {tick(time)}
          </span>
        ))}
      </div>
      {lanes.map((attempts, at) => (
        <Lane key={at} name={`Worker ${at + 1}`} attempts={attempts} period={period} onSelect={onSelect} />
      ))}
    </div>
  );
}
