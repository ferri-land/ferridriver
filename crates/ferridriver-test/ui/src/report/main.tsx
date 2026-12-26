// The HTML report: a run that is over, in one file that opens from disk.

import { effect } from '@preact/signals';
import { render } from 'preact';
import { type Annotation, type Failure, type Loads, type Test, haystackOf, verdictOf } from '../model';
import { Icon } from '../shared/basics';
import { browse, counts, filterText, grouping, loads, projects, select, selectedId, sort, theme, type Theme, verdicts, view, type View } from '../shared/browse';
import { Detail } from '../shared/detail';
import { Errors } from '../shared/details';
import { duration, plural } from '../shared/format';
import { Board, Header, Overlays, listenToKeys } from '../shared/shell';
import { Sidebar } from '../shared/sidebar';
import type { Sort } from '../tree';
import type { Verdict } from '../model';

/** What `reporter/html.rs` writes. */
type Report = {
  title?: string;
  tests: Omit<Test, 'verdict' | 'haystack'>[];
  projects: string[];
  errors: Failure[];
  loads?: Loads;
  duration: number;
  startTime: number;
  metadata?: Record<string, unknown>;
  mergeFiles: boolean;
  noCopyPrompt: boolean;
};

const report: Report = JSON.parse(document.getElementById('report-data')!.textContent!);

const tests = new Map<string, Test>();
for (const told of report.tests) {
  const test: Test = { ...told, verdict: 'none', haystack: haystackOf(told) };
  test.verdict = verdictOf(test);
  const notes = [...test.annotations, ...test.results.flatMap(result => result.annotations)];
  const said = [...notes.map(({ type, description }: Annotation) => `${type} ${description ?? ''}`), ...test.results.flatMap(result => result.errors.map(error => error.message))];
  test.haystack += ` ${said.join(' ').toLowerCase()}`;
  tests.set(test.id, test);
}

if (report.mergeFiles) {
  grouping.value = 'block';
  sort.value = 'name';
}
loads.value = report.loads;
browse({ tests, projects: () => report.projects, root: () => '' });

// Where the reader is stands in the address, so that a link leads there.
function restore() {
  const at = new URLSearchParams(location.hash.slice(1));
  filterText.value = at.get('q') ?? '';
  verdicts.value = new Set((at.get('status')?.split(',') ?? []) as Verdict[]);
  projects.value = at.getAll('project');
  view.value = (at.get('view') ?? 'tests') as View;
  const chosen = at.get('test');
  selectedId.value = chosen ?? undefined;
}
restore();
addEventListener('hashchange', restore);
effect(() => {
  const at = new URLSearchParams();
  if (filterText.value) at.set('q', filterText.value);
  if (verdicts.value.size) at.set('status', [...verdicts.value].join(','));
  for (const name of projects.value) at.append('project', name);
  if (view.value !== 'tests') at.set('view', view.value);
  if (selectedId.value) at.set('test', selectedId.value);
  const hash = at.toString();
  if (hash !== location.hash.slice(1)) history.replaceState(null, '', hash ? `#${hash}` : location.pathname + location.search);
});
if (!selectedId.value) {
  const failed = [...tests.values()].find(test => test.verdict === 'failed');
  if (failed && view.value === 'tests') select(failed);
}

const Choice = <T extends string>({ name, value, options }: { name: string; value: { value: T }; options: [T, string][] }) => (
  <select aria-label={name} title={name} value={value.value} onChange={event => (value.value = event.currentTarget.value as T)}>
    {options.map(([id, title]) => (
      <option key={id} value={id}>
        {title}
      </option>
    ))}
  </select>
);

const Controls = () => (
  <div class="controls">
    <Choice<Sort>
      name="Order"
      value={sort}
      options={[
        ['order', 'As written'],
        ['failed', 'Failed first'],
        ['slowest', 'Slowest first'],
        ['name', 'By name'],
      ]}
    />
    <span class="space" />
    <Choice<Theme>
      name="Theme"
      value={theme}
      options={[
        ['system', 'As the system'],
        ['light', 'Light'],
        ['dark', 'Dark'],
      ]}
    />
  </div>
);

const said = (value: unknown) => (typeof value === 'object' ? JSON.stringify(value) : String(value));

function Facts() {
  const facts = Object.entries(report.metadata ?? {});
  if (!facts.length) return null;
  return (
    <details class="terminal">
      <summary>About the run</summary>
      <dl class="facts">
        {facts.map(([name, value]) => (
          <div key={name}>
            <dt>{name}</dt>
            <dd>{said(value)}</dd>
          </div>
        ))}
      </dl>
    </details>
  );
}

const App = () => (
  <>
    <Header title={report.title ?? 'ferridriver'}>
      {!!counts.value.none && <span>{counts.value.none} not run</span>}
      <span>{duration(report.duration)}</span>
      <time dateTime={new Date(report.startTime).toISOString()}>{new Date(report.startTime).toLocaleString()}</time>
    </Header>
    <div class="body">
      <Sidebar controls={<Controls />} footer={plural(counts.value.total, 'test')} empty="The run had none." />
      <div class="content">
        {!!report.errors.length && (
          <section class="problems" role="alert">
            <header>
              <strong>
                <Icon name="failed" /> What went wrong outside of the tests
              </strong>
            </header>
            <Errors errors={report.errors} />
          </section>
        )}
        {view.value === 'tests' ? <Detail hasPrompt={!report.noCopyPrompt} /> : <Board />}
        <Facts />
      </div>
    </div>
    <Overlays keys={[]} />
  </>
);

listenToKeys([]);
render(<App />, document.getElementById('app')!);
