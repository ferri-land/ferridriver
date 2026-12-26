// The chosen test: what it is, which of its results is on show, and that in tabs.

import { effect, signal } from '@preact/signals';
import { type ComponentChildren, Fragment } from 'preact';

import { follow } from '../follow';
import {
  type Annotation,
  fullTitle,
  lastFailed,
  type Location,
  type Result,
  type Snapshot,
  type Test,
  verdictOf,
} from '../model';
import { Button, CopyButton } from '../parts/button';
import { Segments } from '../parts/choice';
import { classes } from '../parts/classes';
import { Empty } from '../parts/empty';
import { type Tab, Tabs } from '../parts/tabs';
import { Badge, verdictClass, VerdictIcon } from '../parts/verdict';
import { Attachments, Output } from './attachments';
import { selected, selectedId, selectedTicked, selectOne, ticked, variants } from './browse';
import { Errors } from './errors';
import { duration, plural } from './format';
import { Place } from './place';
import { promptFor } from './prompt';
import { SnapshotCard } from './snapshots';
import { Steps } from './steps';

export type Shown = {
  test: Test;
  result: Result | undefined;
  /** Another each time that the test changed, which it does in place. */
  version: number;
};

/** What can be done with the test, on a page that can run it. */
export type DetailActions = {
  isRunning: () => boolean;
  run: (test: Test, times?: number) => void;
  open: (location: Location) => void;
  accept: (test: Test, snapshot: Snapshot) => void;
  urlOf: (path: string) => string;
};

export type OwnTabProps = Shown & { isShown: boolean };

/** A tab that only one kind of page has. */
export type OwnTab = {
  id: string;
  title: string;
  isFor: (test: Test) => boolean;
  /** Told whether it is on show if it is to stay when it is not. */
  stays?: boolean;
  view: (props: OwnTabProps) => ComponentChildren;
};

const chosenTab = signal('');
/** A result other than the last, by its identity. */
export const chosenResult = signal<string | undefined>(undefined);

effect(() => {
  follow(selectedId);
  chosenResult.value = undefined;
});

function resultOf(test: Test): Result | undefined {
  const chosen = test.results.find(result => result.id === chosenResult.value);
  return chosen ?? (test.verdict === 'failed' ? lastFailed(test) : test.results.at(-1));
}

type ProjectsProps = { test: Test };

/** The projects that have the test, to look at it in another. */
function Projects({ test }: ProjectsProps) {
  follow(ticked);
  const all = variants.value;
  if (all.length < 2) return test.project ? <span>{test.project}</span> : null;
  return (
    <Segments
      label="Project"
      value={test.id}
      options={all.map(({ id, project, verdict }) => ({ value: id, title: project, verdict }))}
      onChange={id => selectOne(all.find(one => one.id === id))}
    />
  );
}

type NoteProps = { annotation: Annotation };

const Note = ({ annotation: { type, description } }: NoteProps) => (
  <span class="note">{description ? `${type}: ${description}` : type}</span>
);

type FactsProps = { test: Test; result: Result | undefined; does: DetailActions | undefined };

const Facts = ({ test, result, does }: FactsProps) => (
  <div class="detail-facts">
    <Place location={test} open={does?.open} />
    <Projects test={test} />
    {result && result.duration >= 0 && test.verdict !== 'skipped' && <span>{duration(result.duration)}</span>}
    {test.tags.map(tag => (
      <span class="chip tag" key={tag}>
        {tag}
      </span>
    ))}
    {[...test.annotations, ...(result?.annotations ?? [])].map((annotation, at) => (
      <Note key={at} annotation={annotation} />
    ))}
  </div>
);

function resultName({ repeat, retry }: Result) {
  if (!repeat && !retry) return 'First';
  return [repeat && `#${repeat + 1}`, retry && `Retry ${retry}`].filter(Boolean).join(', ');
}

type ResultsProps = { test: Test; shown: Result | undefined };

/** The results of a test that has several, by retries or repetitions. */
function Results({ test, shown }: ResultsProps) {
  if (test.results.length < 2) return null;
  return (
    <fieldset class="chips" aria-label={plural(test.results.length, 'result')}>
      {test.results.map(result => (
        <button
          type="button"
          key={result.id}
          class={classes('chip', verdictClass(verdictOf({ ...test, results: [result] })))}
          aria-pressed={result === shown}
          onClick={() => {
            chosenResult.value = result.id;
          }}
        >
          {resultName(result)} <small>{duration(result.duration)}</small>
        </button>
      ))}
    </fieldset>
  );
}

type RunButtonsProps = { test: Test; does: DetailActions };

const RunButtons = ({ test, does }: RunButtonsProps) => (
  <>
    <Button
      icon="retry"
      title="Run it ten times, to see whether it is flaky"
      disabled={does.isRunning()}
      onClick={() => does.run(test, 10)}
    >
      ×10
    </Button>
    <Button look="primary" icon="play" disabled={does.isRunning()} onClick={() => does.run(test)}>
      Run
    </Button>
  </>
);

type HeadProps = FactsProps & { hasPrompt: boolean };

const Head = ({ test, result, does, hasPrompt }: HeadProps) => (
  <header>
    <div class="detail-title">
      <VerdictIcon verdict={test.verdict} />
      <h1 title={fullTitle(test)}>
        {!!test.path.length && <span class="path">{test.path.join(' › ')}</span>}
        <span class="name">{test.title}</span>
      </h1>
      <Badge verdict={test.verdict} />
      <span class="space" />
      {hasPrompt && !!result?.errors.length && (
        <CopyButton text={() => promptFor(test, result)}>Copy as prompt</CopyButton>
      )}
      {does && <RunButtons test={test} does={does} />}
    </div>
    <Facts test={test} result={result} does={does} />
    <Results test={test} shown={result} />
  </header>
);

type ResultTab = Tab & { view: () => ComponentChildren };

type ResultTabsProps = Shown & { does: DetailActions | undefined; hasTrace: boolean };

/** The tabs that `result` has something for. */
function tabsOf({ test, result, version, does, hasTrace }: ResultTabsProps): ResultTab[] {
  if (!result)
    return [
      { id: 'steps', title: 'Steps', view: () => <Empty title="Not run yet">Run it to see what it does.</Empty> },
    ];
  const { errors, snapshots, output } = result;
  // The trace has a tab of its own where it can be shown.
  const attachments = result.attachments.filter(({ name }) => !hasTrace || name !== 'trace');
  const accept = (snapshot: Snapshot) => (does && !does.isRunning() ? () => does.accept(test, snapshot) : undefined);
  const steps = () => <Steps key={result.id} result={result} open={does?.open} version={version} />;
  const cards = () => (
    <div class="pane">
      {snapshots.map((snapshot, at) => (
        <SnapshotCard
          key={at}
          snapshot={snapshot}
          attachments={result.attachments}
          baseline={does?.urlOf(snapshot.snapshot_path)}
          accept={accept(snapshot)}
        />
      ))}
    </div>
  );
  const tabs: (ResultTab & { isEmpty?: boolean })[] = [
    {
      id: 'errors',
      title: 'Errors',
      count: errors.length,
      isBad: true,
      isEmpty: !errors.length,
      view: () => <Errors errors={errors} open={does?.open} />,
    },
    { id: 'steps', title: 'Steps', view: steps },
    { id: 'snapshots', title: 'Snapshots', count: snapshots.length, isEmpty: !snapshots.length, view: cards },
    {
      id: 'attachments',
      title: 'Attachments',
      count: attachments.length,
      isEmpty: !attachments.length,
      view: () => <Attachments attachments={attachments} />,
    },
    {
      id: 'output',
      title: 'Output',
      isEmpty: !output.length,
      view: () => <Output output={output} version={version} />,
    },
  ];
  return tabs.filter(tab => !tab.isEmpty);
}

/** The tab to begin with: images that differ say more than anything else. */
function firstTab(result: Result | undefined, tabs: Tab[]) {
  if (result?.snapshots.some(snapshot => snapshot.failed)) return 'snapshots';
  return tabs[0]!.id;
}

type DetailProps = {
  does?: DetailActions;
  own?: OwnTab[];
  /** Whether a failure can be copied for a coding agent. */
  hasPrompt?: boolean;
};

export function Detail({ does, own = [], hasPrompt = true }: DetailProps) {
  const test = selected.value;
  const version = selectedTicked.value;
  if (!test)
    return (
      <Empty title="Choose a test">
        <span>
          Its result shows here. <kbd>j</kbd> and <kbd>k</kbd> go through the tests, <kbd>n</kbd> goes to the next
          failure.
        </span>
      </Empty>
    );
  const result = resultOf(test);
  const shown: Shown = { test, result, version };
  const special = own.filter(tab => tab.isFor(test));
  const common = tabsOf({ ...shown, does, hasTrace: special.some(tab => tab.id === 'trace') });
  const tabs = [...special, ...common];
  const current = tabs.some(tab => tab.id === chosenTab.value) ? chosenTab.value : firstTab(result, tabs);
  return (
    <main class="detail">
      <Head test={test} result={result} does={does} hasPrompt={hasPrompt} />
      <Tabs
        tabs={tabs}
        current={current}
        onSelect={id => {
          chosenTab.value = id;
        }}
      />
      <div class="tab-body" role="tabpanel" aria-labelledby={`tab-${current}`}>
        {special
          .filter(tab => tab.stays || tab.id === current)
          .map(tab => (
            <Fragment key={tab.id}>{tab.view({ ...shown, isShown: tab.id === current })}</Fragment>
          ))}
        {common.find(tab => tab.id === current)?.view()}
      </div>
    </main>
  );
}
