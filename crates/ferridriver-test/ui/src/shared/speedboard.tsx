import { durationOf, fullTitle, type Test } from '../model';
import { Bar } from '../parts/bar';
import { Empty } from '../parts/empty';
import { verdictClass, VerdictIcon } from '../parts/verdict';
import { duration, percentile } from './format';

type Fact = { name: string; value: string };

type FactsProps = { facts: Fact[] };

const Facts = ({ facts }: FactsProps) => (
  <dl class="cards">
    {facts.map(({ name, value }) => (
      <div key={name}>
        <dt>{name}</dt>
        <dd>{value}</dd>
      </div>
    ))}
  </dl>
);

type SpeedRowProps = { test: Test; share: number; onSelect: (test: Test) => void };

const SpeedRow = ({ test, share, onSelect }: SpeedRowProps) => (
  <button type="button" onClick={() => onSelect(test)}>
    <VerdictIcon verdict={test.verdict} />
    <span class="speed-title" title={fullTitle(test)}>
      {fullTitle(test)}
    </span>
    <small>{test.project}</small>
    <Bar share={share} tone={verdictClass(test.verdict)} />
    <span class="time">{duration(durationOf(test))}</span>
  </button>
);

const SHOWN = 200;

type SpeedboardProps = { tests: Test[]; onSelect: (test: Test) => void };

/** The slowest tests first. */
export function Speedboard({ tests, onSelect }: SpeedboardProps) {
  const ran = tests
    .filter(test => durationOf(test) >= 0 && test.verdict !== 'skipped')
    .sort((a, b) => durationOf(b) - durationOf(a));
  if (!ran.length) return <Empty title="Nothing has run yet">Run some tests to see which are slow.</Empty>;
  const times = ran.map(durationOf).reverse();
  const most = times.at(-1) || 1;
  const total = times.reduce((sum, time) => sum + time, 0);
  return (
    <div class="board">
      <Facts
        facts={[
          { name: 'Runs', value: String(ran.length) },
          { name: 'Time in tests', value: duration(total) },
          { name: 'Half are under', value: duration(percentile(times, 0.5)) },
          { name: '95% are under', value: duration(percentile(times, 0.95)) },
          { name: 'Slowest', value: duration(most) },
        ]}
      />
      <ol class="speed">
        {ran.slice(0, SHOWN).map(test => (
          <li key={test.id}>
            <SpeedRow test={test} share={durationOf(test) / most} onSelect={onSelect} />
          </li>
        ))}
      </ol>
      {ran.length > SHOWN && (
        <p class="note">
          The {SHOWN} slowest of {ran.length}.
        </p>
      )}
    </div>
  );
}
