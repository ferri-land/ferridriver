// What one result of a test came to, in parts.

import { useState } from 'preact/hooks';
import type { Attachment, Failure, Location, Result, Step } from '../model';
import { CopyButton, Empty, Icon } from './basics';
import { baseName, bytes, duration, plain } from './format';
import { openImage } from './images';

type Open = ((location: Location) => void) | undefined;
/** Another each time that what is shown has changed, as it does in place while a test runs. */
type Version = { version?: number | undefined };

export const Place = ({ location, open }: { location: Location; open: Open }) => {
  const text = `${baseName(location.file)}:${location.line}`;
  if (!open) return <span class="place">{text}</span>;
  return (
    <button type="button" class="place" title={`Open ${location.file}:${location.line}`} onClick={() => open(location)}>
      {text}
    </button>
  );
};

const longest = (steps: Step[]): number => steps.reduce((most, step) => Math.max(most, step.duration, longest(step.steps)), 1);

const matches = (step: Step, text: string): boolean =>
  `${step.title} ${step.subtitle ?? ''}`.toLowerCase().includes(text) || step.steps.some(inner => matches(inner, text));

function StepRow({ step, most, text, open, version }: { step: Step; most: number; text: string; open: Open } & Version) {
  const [isOpen, setOpen] = useState(!!step.error);
  const inner = text ? step.steps.filter(inner => matches(inner, text)) : step.steps;
  const isShown = isOpen || !!text;
  const state = step.duration < 0 ? 'running' : step.error ? 'failed' : step.skipped ? 'skipped' : 'passed';
  return (
    <li>
      <div class={`step ${state}`}>
        <button type="button" class="twist" disabled={!inner.length && !step.snippet} aria-expanded={isShown} aria-label="Inner steps" onClick={() => setOpen(!isOpen)}>
          {(!!inner.length || step.snippet) && <Icon name="chevron" />}
        </button>
        <span class={`verdict verdict-${state}`}>
          <Icon name={state} />
        </span>
        <span class="step-title">
          {step.title}
          {step.subtitle && <code>{step.subtitle}</code>}
          {step.hasAttachments && <Icon name="clip" title="Has attachments" />}
        </span>
        {step.location && <Place location={step.location} open={open} />}
        <span class="step-time">
          <span class="bar" style={{ width: `${(100 * Math.max(0, step.duration)) / most}%` }} />
          {duration(step.duration)}
        </span>
      </div>
      {step.error && isShown && !inner.some(step => step.error) && <pre class="step-error">{plain(step.error)}</pre>}
      {isOpen && step.snippet && <pre class="step-source">{step.snippet}</pre>}
      {isShown && !!inner.length && (
        <ol class="steps">
          {inner.map(step => (
            <StepRow key={step.id} {...{ step, most, text, open, version }} />
          ))}
        </ol>
      )}
    </li>
  );
}

export function Steps({ result, open, version }: { result: Result; open?: Open | undefined } & Version) {
  const [text, setText] = useState('');
  const needle = text.trim().toLowerCase();
  const steps = needle ? result.steps.filter(step => matches(step, needle)) : result.steps;
  if (!result.steps.length) return <Empty title="No steps">This result has none to show.</Empty>;
  const most = longest(result.steps);
  return (
    <div class="pane">
      <input class="field" type="search" placeholder="Filter steps" value={text} onInput={event => setText(event.currentTarget.value)} />
      <ol class="steps">
        {steps.map(step => (
          <StepRow key={step.id} {...{ step, most, open, version }} text={needle} />
        ))}
      </ol>
    </div>
  );
}

const Diff = ({ text }: { text: string }) => (
  <pre class="diff">
    {plain(text)
      .split('\n')
      .map((line, at) => (
        <span key={at} class={/^\s*\+/.test(line) ? 'added' : /^\s*-/.test(line) ? 'removed' : undefined}>
          {`${line}\n`}
        </span>
      ))}
  </pre>
);

function ErrorCard({ error, open }: { error: Failure; open: Open }) {
  return (
    <section class="error-card">
      <pre class="error-message">{plain(error.message)}</pre>
      {error.location && <Place location={error.location} open={open} />}
      {error.diff && <Diff text={error.diff} />}
      {error.snippet && <pre class="snippet">{plain(error.snippet)}</pre>}
      {error.stack && (
        <details open={!error.snippet && !error.diff}>
          <summary>Stack</summary>
          <pre>{plain(error.stack)}</pre>
        </details>
      )}
      {error.errorContext && (
        <details>
          <summary>Page as assistive technology has it</summary>
          <pre>{error.errorContext}</pre>
        </details>
      )}
    </section>
  );
}

export const Errors = ({ errors, open }: { errors: Failure[]; open?: Open | undefined }) =>
  errors.length ? (
    <div class="pane">
      {errors.map((error, at) => (
        <ErrorCard key={at} error={error} open={open} />
      ))}
    </div>
  ) : (
    <Empty title="No errors" />
  );

/** A trace has a viewer of its own, which a page that opens from disk cannot have. */
function TraceCommand({ file }: { file: string }) {
  const command = `ferridriver trace view ${/\s/.test(file) ? JSON.stringify(file) : file}`;
  return (
    <div class="trace-command">
      <code>{command}</code>
      <CopyButton text={() => command}>Copy</CopyButton>
    </div>
  );
}

function AttachmentCard({ attachment }: { attachment: Attachment }) {
  const { name, contentType, url, text, path, size } = attachment;
  const kind = contentType.split('/')[0];
  return (
    <figure class="attachment">
      {kind === 'image' && url && (
        <button type="button" class="thumbnail" title={`Look at ${name}`} onClick={() => openImage(name, url)}>
          <img src={url} alt={name} loading="lazy" />
        </button>
      )}
      {kind === 'video' && url && <video src={url} controls preload="metadata" />}
      {text !== undefined && <pre>{text.length > 20_000 ? `${text.slice(0, 20_000)}\n…` : text}</pre>}
      {name === 'trace' && (path || url) && <TraceCommand file={path ?? decodeURIComponent(url!)} />}
      <figcaption>
        <Icon name="clip" />
        {url ? (
          <a href={url} download={baseName(attachment.path ?? name)}>
            {name}
          </a>
        ) : (
          (path ?? name)
        )}
        <small>{[contentType, size !== undefined && bytes(size)].filter(Boolean).join(', ')}</small>
      </figcaption>
    </figure>
  );
}

export const Attachments = ({ attachments }: { attachments: Attachment[] }) =>
  attachments.length ? (
    <div class="pane attachments">
      {attachments.map((attachment, at) => (
        <AttachmentCard key={at} attachment={attachment} />
      ))}
    </div>
  ) : (
    <Empty title="No attachments" />
  );

export function Output({ output }: { output: Result['output'] } & Version) {
  if (!output.length) return <Empty title="No output">What the test prints shows up here as it runs.</Empty>;
  return (
    <pre class="pane output">
      {output.map(({ stream, text }, at) => (
        <span key={at} class={stream}>
          {plain(text)}
        </span>
      ))}
    </pre>
  );
}
