// The HTML report: a run that is over, in one file that opens from disk.

import { render } from 'preact';

import { type Failure, haystackOf, type Loads, type Result, type Test, verdictOf } from '../model';
import { Select } from '../parts/choice';
import { browse, counts, grouping, loads, selectedId, selectOne, sort, theme, view } from '../shared/browse';
import { Detail } from '../shared/detail';
import { duration } from '../shared/format';
import { listenToKeys } from '../shared/keys';
import { Problems } from '../shared/problems';
import { SORTS, THEMES } from '../shared/settings';
import { Header, Overlays, Page } from '../shared/shell';
import { Sidebar } from '../shared/sidebar';
import { followAddress } from './address';

type ReportTest = Omit<Test, 'verdict' | 'haystack'>;

/** What `reporter/html.rs` writes. */
type Report = {
  title?: string;
  tests: ReportTest[];
  projects: string[];
  errors: Failure[];
  loads?: Loads;
  duration: number;
  startTime: number;
  metadata?: Record<string, unknown>;
  mergeFiles: boolean;
  noCopyPrompt: boolean;
};

const report = JSON.parse(document.getElementById('report-data')!.textContent) as Report;

const saidBy = ({ annotations, errors }: Result) => [
  ...annotations.map(({ type, description }) => `${type} ${description ?? ''}`),
  ...errors.map(error => error.message),
];

/** `told` as the page has it, which finds a test by its errors and annotations too. */
function testOf(told: ReportTest): Test {
  const notes = told.annotations.map(({ type, description }) => `${type} ${description ?? ''}`);
  const said = [...notes, ...told.results.flatMap(saidBy)].join(' ').toLowerCase();
  const test: Test = { ...told, verdict: 'none', haystack: `${haystackOf(told)} ${said}` };
  test.verdict = verdictOf(test);
  return test;
}

const tests = new Map(report.tests.map(told => [told.id, testOf(told)]));

if (report.mergeFiles) {
  grouping.value = 'block';
  sort.value = 'name';
}
loads.value = report.loads;
browse({ tests, projects: () => report.projects, root: () => '' });
followAddress();
if (!selectedId.value && view.value === 'tests') selectOne([...tests.values()].find(test => test.verdict === 'failed'));

const Controls = () => (
  <div class="controls">
    <Select
      label="Order"
      value={sort.value}
      options={SORTS}
      onChange={value => {
        sort.value = value;
      }}
    />
    <span class="space" />
    <Select
      label="Theme"
      value={theme.value}
      options={THEMES}
      onChange={value => {
        theme.value = value;
      }}
    />
  </div>
);

const said = (value: unknown) => (typeof value === 'string' ? value : JSON.stringify(value));

function Metadata() {
  const entries = Object.entries(report.metadata ?? {});
  if (!entries.length) return null;
  return (
    <details class="terminal">
      <summary>About the run</summary>
      <dl class="facts">
        {entries.map(([name, value]) => (
          <div key={name}>
            <dt>{name}</dt>
            <dd>{said(value)}</dd>
          </div>
        ))}
      </dl>
    </details>
  );
}

function RunTime() {
  const started = new Date(report.startTime);
  const notRun = counts.value.none;
  return (
    <>
      {!!notRun && <span>{notRun} not run</span>}
      <span>Ran for {duration(report.duration)}</span>
      <time dateTime={started.toISOString()}>{started.toLocaleString()}</time>
    </>
  );
}

const App = () => (
  <>
    <Header title={report.title ?? 'ferridriver'}>
      <RunTime />
    </Header>
    <Page
      sidebar={<Sidebar controls={<Controls />} empty="The run had none." />}
      before={<Problems errors={report.errors} />}
      detail={<Detail hasPrompt={!report.noCopyPrompt} />}
      after={<Metadata />}
    />
    <Overlays keys={[]} />
  </>
);

listenToKeys([]);
render(<App />, document.getElementById('app')!);
