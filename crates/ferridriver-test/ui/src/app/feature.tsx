// A feature as it is written, with what became of each scenario and step beside it.

import { useEffect, useState } from 'preact/hooks';

import { follow } from '../follow';
import type { Step, Test, Verdict } from '../model';
import { classes } from '../parts/classes';
import { Empty } from '../parts/empty';
import { VerdictIcon } from '../parts/verdict';
import { ticked } from '../shared/browse';
import type { OwnTabProps } from '../shared/detail';
import { Message } from '../shared/errors';
import { duration } from '../shared/format';
import { verdictOfStep } from '../shared/steps';
import * as app from './state';

const KEYWORD = /^(\s*)([^\s:]+(?: [^\s:]+)?:|\*|\S+)(\s.*)?$/;
/** Comments, tags, tables and the fences of a text. */
const NO_STEP = /^\s*(#|@|\||""")/;

function* stepsIn(file: string, steps: Step[]): Generator<[line: number, step: Step]> {
  for (const step of steps) {
    if (step.location?.file === file) yield [step.location.line, step];
    yield* stepsIn(file, step.steps);
  }
}

/** The text of `file`, read again when `version` is another. `null` if it cannot be read. */
function useText(file: string, version: unknown) {
  const [text, setText] = useState<string | null | undefined>();
  useEffect(() => {
    const abort = new AbortController();
    fetch(app.fileUrl(file), { signal: abort.signal }).then(
      async response => setText(response.ok ? await response.text() : null),
      () => !abort.signal.aborted && setText(null),
    );
    return () => abort.abort();
  }, [file, version]);
  return text;
}

type FeatureResults = {
  /** What became of the scenario, or the row of an outline, that begins on a line. */
  scenarios: Map<number, Verdict>;
  steps: Map<number, Step>;
  /** The steps of the chosen scenario, whose errors are told in full. */
  own: Set<Step>;
};

function resultsOf({ test, result }: OwnTabProps): FeatureResults {
  const isBeside = (other: Test) => other.file === test.file && other.project === test.project;
  const all = [...app.model.tests.values()].filter(isBeside);
  const steps = new Map<number, Step>();
  for (const other of all) {
    // The rows of an outline share their lines: one that failed is shown before others.
    for (const [line, step] of stepsIn(test.file, other.results.at(-1)?.steps ?? []))
      if (step.error || !steps.has(line)) steps.set(line, step);
  }
  const chosen = [...stepsIn(test.file, result?.steps ?? [])];
  for (const [line, step] of chosen) steps.set(line, step);
  return {
    scenarios: new Map(all.map(other => [other.line, other.verdict])),
    steps,
    own: new Set(chosen.map(([, step]) => step)),
  };
}

type SourceProps = { text: string };

function Source({ text }: SourceProps) {
  if (NO_STEP.test(text)) return <i>{text}</i>;
  const [, indent, keyword, rest] = KEYWORD.exec(text) ?? [];
  return (
    <>
      {indent}
      <b>{keyword}</b>
      {rest}
    </>
  );
}

type LineProps = {
  number: number;
  text: string;
  verdict: Verdict | undefined;
  step: Step | undefined;
  /** Why the step failed, if that is to be told. */
  error: string | undefined;
  isChosen: boolean;
};

const Line = ({ number, text, verdict, step, error, isChosen }: LineProps) => (
  <li class={classes(step && verdict, isChosen && 'current')}>
    <span class="line-number">{number}</span>
    {verdict ? <VerdictIcon verdict={verdict} /> : <span />}
    <code>
      <Source text={text} />
    </code>
    {step && <small>{duration(step.duration)}</small>}
    {error && (
      <div class="step-error">
        <Message text={error} />
      </div>
    )}
  </li>
);

export function Feature(shown: OwnTabProps) {
  // The other scenarios go on too.
  follow(ticked);
  const { test, result } = shown;
  const text = useText(test.file, result?.startTime);
  if (text === undefined) return null;
  if (text === null) return <Empty title="The feature cannot be read" />;
  const { scenarios, steps, own } = resultsOf(shown);
  return (
    <ol class="pane feature">
      {text
        .trimEnd()
        .split('\n')
        .map((line, at) => {
          const number = at + 1;
          const step = steps.get(number);
          return (
            <Line
              key={number}
              number={number}
              text={line}
              verdict={step ? verdictOfStep(step) : scenarios.get(number)}
              step={step}
              error={step && own.has(step) ? step.error : undefined}
              isChosen={number === test.line}
            />
          );
        })}
    </ol>
  );
}
