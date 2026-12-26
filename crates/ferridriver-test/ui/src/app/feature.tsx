// A scenario as it is written, with what became of each step beside it.

import { useEffect, useState } from 'preact/hooks';
import type { Result, Step, Test } from '../model';
import { Empty, Icon } from '../shared/basics';
import { duration, plain } from '../shared/format';
import * as app from './state';

const KEYWORD = /^(\s*)([^\s:]+(?: [^\s:]+)?:|\*|\S+)(\s.*)?$/;

function* stepsIn(file: string, steps: Step[]): Generator<Step> {
  for (const step of steps) {
    if (step.location?.file === file) yield step;
    yield* stepsIn(file, step.steps);
  }
}

export function Feature({ test, result }: { test: Test; result: Result | undefined; version: number }) {
  const [text, setText] = useState<string | undefined>();
  useEffect(() => {
    let isCurrent = true;
    fetch(app.fileUrl(test.file)).then(async response => {
      const text = response.ok ? await response.text() : undefined;
      if (isCurrent) setText(text);
    });
    return () => {
      isCurrent = false;
    };
  }, [test.file, result?.startTime]);
  if (text === undefined) return <Empty title="The feature cannot be read" />;

  const steps = new Map<number, Step>();
  for (const step of stepsIn(test.file, result?.steps ?? [])) steps.set(step.location!.line, step);
  return (
    <ol class="pane feature">
      {text.split('\n').map((line, at) => {
        const step = steps.get(at + 1);
        const state = step && (step.duration < 0 ? 'running' : step.error ? 'failed' : step.skipped ? 'skipped' : 'passed');
        const [, indent = '', keyword = '', rest = ''] = KEYWORD.exec(line) ?? [];
        const isNote = /^\s*(#|@|\||""")/.test(line);
        return (
          <li key={at} class={[state, at + 1 === test.line && 'current'].filter(Boolean).join(' ')}>
            <span class="line-number">{at + 1}</span>
            <span class={`verdict verdict-${state ?? 'none'}`}>{state && <Icon name={state} />}</span>
            <code>
              {isNote ? (
                <i>{line}</i>
              ) : (
                <>
                  {indent}
                  <b>{keyword}</b>
                  {rest}
                </>
              )}
            </code>
            {step && <small>{duration(step.duration)}</small>}
            {step?.error && <pre class="step-error">{plain(step.error)}</pre>}
          </li>
        );
      })}
    </ol>
  );
}
