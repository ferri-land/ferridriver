import { effect, signal } from '@preact/signals';
import { type ComponentChildren, Fragment } from 'preact';
import { type Location, type Result, type Snapshot, type Test, durationOf, lastFailed, verdictOf } from '../model';
import { Badge, CopyButton, Empty, Icon, type TabName, Tabs, VerdictIcon } from './basics';
import { Attachments, Errors, Output, Place, Steps } from './details';
import { duration, plural } from './format';
import { SnapshotCard } from './images';
import { promptFor } from './prompt';
import { selected, selectedId, selectedTicked } from './browse';

export type Shown = { test: Test; result: Result | undefined; version: number };

/** What can be done with the test, on a page that can run it. */
export type DetailActions = {
  isRunning: () => boolean;
  run: (test: Test, times?: number) => void;
  open: (location: Location) => void;
  accept: (test: Test, snapshot: Snapshot) => void;
  urlOf: (path: string) => string;
};

/** A tab that only one kind of page has. */
export type OwnTab = {
  id: string;
  title: string;
  isFor: (test: Test) => boolean;
  /** Told whether it is on show if it is to stay when it is not. */
  stays?: boolean;
  view: (shown: Shown & { isShown: boolean }) => ComponentChildren;
};

const chosenTab = signal('');
/** A result other than the last, by its identity. */
export const chosenResult = signal<string | undefined>(undefined);

effect(() => {
  selectedId.value;
  chosenResult.value = undefined;
});

const resultName = (result: Result) =>
  [result.repeat || result.retry ? '' : 'First', result.repeat && `#${result.repeat + 1}`, result.retry && `retry ${result.retry}`].filter(Boolean).join(' ');

export function Detail({ does, own = [], hasPrompt = true }: { does?: DetailActions; own?: OwnTab[]; hasPrompt?: boolean }) {
  const test = selected.value;
  const version = selectedTicked.value;
  if (!test)
    return (
      <Empty title="Choose a test">
        <span>
          What became of it shows up here. <kbd>j</kbd> and <kbd>k</kbd> go through the tests, <kbd>n</kbd> to the next that failed.
        </span>
      </Empty>
    );
  const result = test.results.find(result => result.id === chosenResult.value) ?? (test.verdict === 'failed' ? lastFailed(test) : test.results.at(-1));
  const special = own.filter(tab => tab.isFor(test));
  const hasTraceTab = special.some(tab => tab.id === 'trace');
  const files = result?.attachments.filter(({ name }) => !hasTraceTab || name !== 'trace') ?? [];
  const tabs: TabName[] = [
    ...special,
    { id: 'errors', title: 'Errors', count: result?.errors.length ?? 0, isBad: true },
    { id: 'steps', title: 'Steps' },
    ...(result?.snapshots.length ? [{ id: 'snapshots', title: 'Snapshots', count: result.snapshots.length }] : []),
    { id: 'attachments', title: 'Attachments', count: files.length },
    { id: 'output', title: 'Output' },
  ];
  const first = special[0]?.id ?? (result?.errors.length ? 'errors' : 'steps');
  const tab = tabs.some(tab => tab.id === chosenTab.value) ? chosenTab.value : first;
  const isRunning = !!does?.isRunning();
  const shown = { test, result, version };
  return (
    <main class="detail">
      <header>
        <div class="detail-title">
          <VerdictIcon verdict={test.verdict} />
          <h1>
            {test.path.map(title => (
              <span key={title}>{title} › </span>
            ))}
            {test.title}
          </h1>
          <Badge verdict={test.verdict} />
        </div>
        <div class="detail-facts">
          <Place location={test} open={does?.open} />
          {test.project && <span>{test.project}</span>}
          {durationOf(test) >= 0 && <span>{duration(result?.duration ?? -1)}</span>}
          {result && <span>worker {result.worker}</span>}
          {test.tags.map(tag => (
            <span class="chip tag" key={tag}>
              {tag}
            </span>
          ))}
          {[...test.annotations, ...(result?.annotations ?? [])].map(({ type, description }, at) => (
            <span class="note" key={at}>
              {type}
              {description && `: ${description}`}
            </span>
          ))}
          <span class="space" />
          {hasPrompt && !!result?.errors.length && <CopyButton text={() => promptFor(test, result)}>Copy as prompt</CopyButton>}
          {does && (
            <>
              <button type="button" class="button" disabled={isRunning} title="Run it ten times, to see whether it is flaky" onClick={() => does.run(test, 10)}>
                <Icon name="retry" /> ×10
              </button>
              <button type="button" class="button primary" disabled={isRunning} onClick={() => does.run(test)}>
                <Icon name="play" /> Run
              </button>
            </>
          )}
        </div>
        {test.results.length > 1 && (
          <div class="chips results" role="group" aria-label={plural(test.results.length, 'result')}>
            {test.results.map(one => (
              <button type="button" key={one.id} class={`chip verdict-${verdictOf({ ...test, results: [one] })}`} aria-pressed={one === result} onClick={() => (chosenResult.value = one.id)}>
                {resultName(one)} <small>{duration(one.duration)}</small>
              </button>
            ))}
          </div>
        )}
      </header>
      <Tabs tabs={tabs} current={tab} onSelect={id => (chosenTab.value = id)} />
      <div class="tab-body" role="tabpanel" aria-labelledby={`tab-${tab}`}>
        {special.map(one => (one.stays || tab === one.id) && <Fragment key={one.id}>{one.view({ ...shown, isShown: tab === one.id })}</Fragment>)}
        {tab === 'errors' && <Errors errors={result?.errors ?? []} open={does?.open} />}
        {tab === 'steps' && (result ? <Steps key={result.id} result={result} open={does?.open} version={version} /> : <Empty title="Not run yet" />)}
        {tab === 'snapshots' && (
          <div class="pane">
            {result?.snapshots.map((snapshot, at) => (
              <SnapshotCard key={at} snapshot={snapshot} attachments={result.attachments} baseline={does?.urlOf(snapshot.snapshot_path)} {...(does && !isRunning && { accept: () => does.accept(test, snapshot) })} />
            ))}
          </div>
        )}
        {tab === 'attachments' && <Attachments attachments={files} />}
        {tab === 'output' && <Output output={result?.output ?? []} version={version} />}
      </div>
    </main>
  );
}
