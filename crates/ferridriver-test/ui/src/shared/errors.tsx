import type { Failure } from '../model';
import { Empty } from '../parts/empty';
import { plain } from './format';
import { type OpenLocation, Place } from './place';

type TextProps = { text: string };

const lineClass = (line: string, at: number) => {
  if (!at) return 'error-title';
  if (/^\s*Expected\b/.test(line)) return 'expected';
  if (/^\s*Received\b/.test(line)) return 'received';
  return undefined;
};

/** What went wrong, of which one looks first for what was expected and what was there. */
export function Message({ text }: TextProps) {
  const [said = '', log] = plain(text).split(/\n+(?=Call log:)/);
  return (
    <pre class="error-message">
      {said.split('\n').map((line, at) => (
        <span key={at} class={lineClass(line, at)}>{`${line}\n`}</span>
      ))}
      {log && <span class="call-log">{`\n${log}`}</span>}
    </pre>
  );
}

const diffClass = (line: string) => {
  if (/^\s*\+/.test(line)) return 'added';
  return /^\s*-/.test(line) ? 'removed' : undefined;
};

const Diff = ({ text }: TextProps) => (
  <pre class="diff">
    {plain(text)
      .split('\n')
      .map((line, at) => (
        <span key={at} class={diffClass(line)}>{`${line}\n`}</span>
      ))}
  </pre>
);

type FoldedProps = { title: string; text: string; isOpen?: boolean };

const Folded = ({ title, text, isOpen = false }: FoldedProps) => (
  <details open={isOpen}>
    <summary>{title}</summary>
    <pre>{plain(text)}</pre>
  </details>
);

type ErrorCardProps = { error: Failure; open?: OpenLocation | undefined };

const ErrorCard = ({ error, open }: ErrorCardProps) => (
  <section class="error-card">
    <Message text={error.message} />
    {error.location && <Place location={error.location} open={open} />}
    {error.diff && <Diff text={error.diff} />}
    {error.snippet && <pre class="snippet">{plain(error.snippet)}</pre>}
    {error.stack && <Folded title="Stack" text={error.stack} isOpen={!error.snippet && !error.diff} />}
    {error.errorContext && <Folded title="Accessibility tree of the page" text={error.errorContext} />}
  </section>
);

type ErrorsProps = { errors: Failure[]; open?: OpenLocation | undefined };

export function Errors({ errors, open }: ErrorsProps) {
  if (!errors.length) return <Empty title="No errors" />;
  return (
    <div class="pane">
      {errors.map((error, at) => (
        <ErrorCard key={at} error={error} open={open} />
      ))}
    </div>
  );
}
