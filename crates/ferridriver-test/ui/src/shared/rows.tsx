// The tree of tests. Only the rows on the screen are drawn: a suite can have tens of thousands.

import { useEffect, useRef, useState } from 'preact/hooks';

import { follow } from '../follow';
import { type Counts, countVerdicts, durationOf, type Location, type Test, type Verdict } from '../model';
import { IconButton } from '../parts/button';
import { classes } from '../parts/classes';
import { Empty } from '../parts/empty';
import { Icon } from '../parts/icon';
import { verdictClass, VerdictIcon } from '../parts/verdict';
import { type Case, type Group, type Row, testsOf, verdictOfAll } from '../tree';
import * as at from './browse';
import { duration } from './format';

/** What can be done with a row's tests, on a page that can run them. */
export type RowActions = {
  isRunning: () => boolean;
  run: (tests: Test[]) => void;
  open: (location: Location) => void;
  /** Whether every test is watched, and so none by itself. */
  watchesAll: () => boolean;
  isWatched: (test: Test) => boolean;
  watch: (tests: Test[]) => void;
};

/** The height of a row, as `style.css` has it. */
const ROW = 26;
/** So many rows are drawn above and below the screen, so that a scroll finds them there. */
const SPARE = 12;
/** So many projects are named in a row. */
const NAMED = 2;

type GroupCountProps = { counts: Counts };

/** What a folded group would hide. */
function GroupCount({ counts }: GroupCountProps) {
  const verdict = (['failed', 'flaky', 'skipped'] as const).find(verdict => counts[verdict]);
  if (!verdict) return null;
  return (
    <small class={classes('total', verdictClass(verdict))}>
      {counts[verdict]} {verdict}
    </small>
  );
}

type WorseProjectsProps = { tests: Test[]; verdict: Verdict };

/** Which projects a test is worse in, where it is not the same in all. */
function WorseProjects({ tests, verdict }: WorseProjectsProps) {
  if (verdict !== 'failed' && verdict !== 'flaky') return null;
  const names = tests.filter(test => test.verdict === verdict).map(test => test.project);
  if (names.length === tests.length) return null;
  const more = names.length - NAMED;
  return (
    <small class={classes('project', verdictClass(verdict))} title={names.join(', ')}>
      {names.slice(0, NAMED).join(', ')}
      {more > 0 && ` +${more}`}
    </small>
  );
}

type RowButtonsProps = { does: RowActions; tests: () => Test[]; location: Location };

function RowButtons({ does, tests, location }: RowButtonsProps) {
  const isWatched = tests().every(does.isWatched);
  const only = (what: () => void) => (event: Event) => {
    event.stopPropagation();
    what();
  };
  return (
    <>
      <span class="row-actions">
        <IconButton icon="play" title="Run" disabled={does.isRunning()} onClick={only(() => does.run(tests()))} />
        <IconButton icon="open" title="Open in the editor" onClick={only(() => does.open(location))} />
      </span>
      {!does.watchesAll() && (
        <IconButton
          icon="eye"
          title={isWatched ? 'Stop watching' : 'Run when its file changes'}
          isOn={isWatched}
          onClick={only(() => does.watch(tests()))}
        />
      )}
    </>
  );
}

type RowProps<Kind extends Row> = { row: Kind; does: RowActions | undefined };

const indent = (row: Row) => ({ paddingLeft: `${6 + row.depth * 14}px` });

function GroupRow({ row, does }: RowProps<Group>) {
  // The group stays the same object as its tests go on, so nothing else has it drawn again.
  follow(at.ticked);
  const isOpen = !at.collapsed.value.has(row.key);
  const { kind, title, file, line, counts } = row;
  return (
    <div
      class={classes('row', kind, does && 'can-run')}
      role="treeitem"
      tabIndex={-1}
      aria-level={row.depth + 1}
      aria-expanded={isOpen}
      style={indent(row)}
      onClick={() => at.toggleGroup(row)}
    >
      <span class="twist">
        <Icon name="chevron" />
      </span>
      <VerdictIcon verdict={verdictOfAll(counts)} />
      <span class="row-title" title={kind === 'file' ? file : title}>
        {title}
      </span>
      {(kind === 'file' || !isOpen) && <GroupCount counts={counts} />}
      {does && <RowButtons does={does} tests={() => [...testsOf(row)]} location={{ file, line }} />}
    </div>
  );
}

function CaseRow({ row, does }: RowProps<Case>) {
  follow(at.ticked);
  const { tests } = row;
  const { title, file, line } = tests[0]!;
  const verdict = verdictOfAll(countVerdicts(tests));
  const longest = Math.max(...tests.map(durationOf));
  return (
    <div
      class={classes('row', 'test', does && 'can-run')}
      role="treeitem"
      tabIndex={-1}
      aria-level={row.depth + 1}
      aria-selected={tests.some(test => test.id === at.selectedId.value)}
      style={indent(row)}
      onClick={() => at.select(tests)}
      onDblClick={() => does?.run(tests)}
    >
      <span class="twist" />
      <VerdictIcon verdict={verdict} />
      <span class="row-title" title={title}>
        {title}
      </span>
      <WorseProjects tests={tests} verdict={verdict} />
      <small class="time">{verdict !== 'skipped' && duration(longest)}</small>
      {does && <RowButtons does={does} tests={() => tests} location={{ file, line }} />}
    </div>
  );
}

/** What of a list is on the screen, and where it is scrolled to. */
function useScroll() {
  const box = useRef<HTMLDivElement>(null);
  const [scroll, setScroll] = useState({ top: 0, height: 800 });
  useEffect(() => {
    const element = box.current!;
    const look = () => setScroll({ top: element.scrollTop, height: element.clientHeight });
    const watch = new ResizeObserver(look);
    watch.observe(element);
    element.addEventListener('scroll', look, { passive: true });
    return () => {
      watch.disconnect();
      element.removeEventListener('scroll', look);
    };
  }, []);
  return { box, scroll };
}

type RowsProps = {
  does?: RowActions | undefined;
  /** What to say where there are no tests at all. */
  empty?: string | undefined;
};

export function Rows({ does, empty }: RowsProps) {
  follow(at.ticked);
  const { box, scroll } = useScroll();
  const rows = at.rows.value;
  const selectedId = at.selectedId.value;
  const total = at.counts.value.total;

  useEffect(() => {
    const place = rows.findIndex(row => row.kind === 'test' && row.tests.some(test => test.id === selectedId));
    const element = box.current!;
    if (place < 0) return;
    const [top, bottom] = [place * ROW, (place + 1) * ROW];
    if (top < element.scrollTop) element.scrollTop = top - ROW;
    else if (bottom > element.scrollTop + element.clientHeight) element.scrollTop = bottom + ROW - element.clientHeight;
  }, [selectedId]);

  const from = Math.max(0, Math.floor(scroll.top / ROW) - SPARE);
  const to = Math.min(rows.length, Math.ceil((scroll.top + scroll.height) / ROW) + SPARE);
  return (
    <div class="rows" ref={box} role="tree" aria-label="Tests" tabIndex={0}>
      <div style={{ height: `${rows.length * ROW}px` }}>
        <div style={{ transform: `translateY(${from * ROW}px)` }}>
          {rows
            .slice(from, to)
            .map(row =>
              row.kind === 'test' ? (
                <CaseRow key={row.key} row={row} does={does} />
              ) : (
                <GroupRow key={row.key} row={row} does={does} />
              ),
            )}
        </div>
      </div>
      {!rows.length && total > 0 && <Empty title="No test matches">Change the filter to see more.</Empty>}
      {!total && empty && <Empty title="No tests">{empty}</Empty>}
    </div>
  );
}
