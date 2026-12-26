// The run as a whole: what was slow, and what ran when.

import { useMemo, useState } from 'preact/hooks';
import { type Load, type Loads, type Result, type Test, durationOf, fullTitle, verdictOf } from '../model';
import { Empty, VerdictIcon, tooltip } from './basics';
import { duration, percentile, plural } from './format';

type Boards = { tests: Test[]; onSelect: (test: Test, result?: Result) => void };

const SHOWN = 200;

type Card = [name: string, value: string];

const Cards = ({ cards }: { cards: Card[] }) => (
  <dl class="cards">
    {cards.map(([name, value]) => (
      <div key={name}>
        <dt>{name}</dt>
        <dd>{value}</dd>
      </div>
    ))}
  </dl>
);

export function Speedboard({ tests, onSelect }: Boards) {
  const ran = tests.filter(test => durationOf(test) >= 0).sort((a, b) => durationOf(b) - durationOf(a));
  if (!ran.length) return <Empty title="Nothing has run yet">Run some tests to see which are slow.</Empty>;
  const times = ran.map(durationOf).reverse();
  const most = times.at(-1) || 1;
  const cards: Card[] = [
    ['Tests', String(ran.length)],
    ['Time in tests', duration(times.reduce((sum, time) => sum + time, 0))],
    ['Half are under', duration(percentile(times, 0.5))],
    ['95% are under', duration(percentile(times, 0.95))],
    ['Slowest', duration(most)],
  ];
  return (
    <div class="board">
      <Cards cards={cards} />
      <ol class="speed">
        {ran.slice(0, SHOWN).map(test => (
          <li key={test.id}>
            <button type="button" onClick={() => onSelect(test)}>
              <VerdictIcon verdict={test.verdict} />
              <span class="speed-title">
                {fullTitle(test)}
                {test.project && <small>{test.project}</small>}
              </span>
              <span class="track">
                <span class={`bar verdict-${test.verdict}`} style={{ width: `${(100 * durationOf(test)) / most}%` }} />
              </span>
              <span class="time">{duration(durationOf(test))}</span>
            </button>
          </li>
        ))}
      </ol>
      {ran.length > SHOWN && <p class="note">The {SHOWN} slowest of {ran.length}.</p>}
    </div>
  );
}

export function Timeline({ tests, onSelect }: Boards) {
  const lanes = useMemo(() => {
    const lanes = new Map<number, { test: Test; result: Result }[]>();
    for (const test of tests)
      for (const result of test.results) {
        if (result.duration < 0 || result.status === 'skipped') continue;
        const lane = lanes.get(result.worker) ?? [];
        lanes.set(result.worker, lane);
        lane.push({ test, result });
      }
    return [...lanes].sort(([a], [b]) => a - b);
  }, [tests]);
  const all = lanes.flatMap(([, lane]) => lane);
  if (!all.length) return <Empty title="Nothing has run yet">Run some tests to see how the workers shared them.</Empty>;
  const from = all.reduce((least, { result }) => Math.min(least, result.startTime), Infinity);
  const span = Math.max(1, all.reduce((most, { result }) => Math.max(most, result.startTime + result.duration), 0) - from);
  const ticks = Array.from({ length: 6 }, (_, at) => (span * at) / 5);
  return (
    <div class="board timeline" onPointerLeave={() => (tooltip.value = undefined)}>
      <div class="ticks">
        {ticks.map(at => (
          <span key={at} style={{ left: `${(100 * at) / span}%` }}>
            {duration(at)}
          </span>
        ))}
      </div>
      {lanes.map(([worker, lane]) => {
        const busy = lane.reduce((sum, { result }) => sum + result.duration, 0);
        return (
          <div class="lane" key={worker}>
            <div class="lane-name">
              Worker {worker}
              <small>
                {plural(lane.length, 'test')}, {Math.min(100, Math.round((100 * busy) / span))}% busy
              </small>
            </div>
            <div class="lane-track">
              {lane.map(({ test, result }) => {
                const verdict = verdictOf({ ...test, results: [result] });
                const text = `${fullTitle(test)}\n${duration(result.duration)}, from ${duration(result.startTime - from)}${result.retry ? `, retry ${result.retry}` : ''}`;
                return (
                  <button
                    type="button"
                    key={result.id}
                    class={`span verdict-${verdict}`}
                    aria-label={text}
                    style={{ left: `${(100 * (result.startTime - from)) / span}%`, width: `max(2px, ${(100 * result.duration) / span}%)` }}
                    onPointerMove={event => (tooltip.value = { x: event.clientX, y: event.clientY, text })}
                    onPointerLeave={() => (tooltip.value = undefined)}
                    onClick={() => {
                      tooltip.value = undefined;
                      onSelect(test, result);
                    }}
                  />
                );
              })}
            </div>
          </div>
        );
      })}
    </div>
  );
}

const PHASES = [
  ['transform', 'Transform', (load: Load) => load.transformMs],
  ['bytecode', 'Compile', (load: Load) => load.bytecodeMs],
  ['evaluate', 'Evaluate', (load: Load) => load.evaluateMs],
] as const;

const took = (load: Load) => load.transformMs + load.bytecodeMs + load.evaluateMs;

const KINDS = [
  ['files', 'Test files', 'What a file needs with all that it imports. What two files import counts for both.'],
  ['packages', 'Packages', 'The modules of one package, without those that it depends on.'],
  ['slowest', 'Modules', 'Each module by itself, without what it imports.'],
] as const;

const milliseconds = (ms: number) => (ms < 10 ? `${ms.toFixed(1)}ms` : duration(ms));

function LoadRow({ load, most }: { load: Load; most: number }) {
  const said = PHASES.map(([, title, of]) => `${title} ${milliseconds(of(load))}`).join(', ');
  return (
    <div class="load" title={said}>
      <span class="speed-title">
        {load.name}
        <small>{load.importedBy ? `from ${load.importedBy}` : load.modules > 1 && plural(load.modules, 'module')}</small>
      </span>
      <span class="phases" role="img" aria-label={said}>
        {PHASES.map(([id, , of]) => (
          <span key={id} class={`phase-${id}`} style={{ width: `${(100 * of(load)) / most}%` }} />
        ))}
      </span>
      <span class="time">{milliseconds(took(load))}</span>
    </div>
  );
}

/** What the test files import, and how long that takes. */
export function Imports({ loads }: { loads: Loads }) {
  const [kind, setKind] = useState<(typeof KINDS)[number][0]>('files');
  const cards: Card[] = [
    ['Modules', String(loads.modules)],
    ['Compiled before', String(loads.cached)],
    ['Compile, on all threads', milliseconds(loads.compileMs)],
    ['Evaluate, one by one', milliseconds(loads.evaluateMs)],
  ];
  const shown = loads[kind];
  const most = Math.max(...shown.map(took), 0.001);
  return (
    <div class="board">
      <Cards cards={cards} />
      <div class="imports-bar">
        <div class="segments" role="group" aria-label="Show">
          {KINDS.map(([id, title]) => (
            <button type="button" key={id} aria-pressed={kind === id} onClick={() => setKind(id)}>
              {title}
            </button>
          ))}
        </div>
        <span class="legend">
          {PHASES.map(([id, title]) => (
            <span key={id}>
              <i class={`phase-${id}`} /> {title}
            </span>
          ))}
        </span>
      </div>
      <p class="note">{KINDS.find(([id]) => id === kind)![2]}</p>
      <ol class="speed">
        {shown.map(load => (
          <li key={load.name}>
            {load.parts?.length ? (
              <details>
                <summary>
                  <LoadRow load={load} most={most} />
                </summary>
                {load.parts.map(part => (
                  <LoadRow key={part.name} load={part} most={most} />
                ))}
              </details>
            ) : (
              <LoadRow load={load} most={most} />
            )}
          </li>
        ))}
      </ol>
      {!shown.length && <Empty title="None" />}
    </div>
  );
}
