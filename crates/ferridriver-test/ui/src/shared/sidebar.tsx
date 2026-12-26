import type { ComponentChildren } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { type Location, type Test, type Verdict, durationOf } from '../model';
import { type Group, type Row, testsOf, verdictOfGroup } from '../tree';
import { Empty, IconButton, Icon, VerdictIcon, verdictName } from './basics';
import { duration } from './format';
import * as at from './browse';

/** What can be done with a row's tests, on a page that can run them. */
export type RowActions = {
  isRunning: () => boolean;
  run: (tests: Test[]) => void;
  open: (location: Location) => void;
  isWatched: (test: Test) => boolean;
  watch: (tests: Test[]) => void;
};

const ROW = 26;
const SPARE = 12;

const groupLabel = ({ counts }: Group) => {
  const done = counts.passed + counts.failed + counts.flaky + counts.skipped;
  return done ? `${counts.passed + counts.flaky}/${counts.total}` : String(counts.total);
};

function RowView({ row, does }: { row: Row; does: RowActions | undefined }) {
  // The row stays the same object as its test goes on, so nothing else has it drawn again.
  at.ticked.value;
  const isGroup = row.kind !== 'test';
  const tests = () => (isGroup ? [...testsOf(row)] : [row.test]);
  const { file, line } = isGroup ? row : row.test;
  const isWatched = !!does && tests().every(does.isWatched);
  const isSelected = !isGroup && row.test.id === at.selectedId.value;
  const isOpen = isGroup && !at.collapsed.value.has(row.key);
  const act = (event: Event, what: () => void) => {
    event.stopPropagation();
    what();
  };
  return (
    <div
      class={`row ${row.kind} ${does ? 'can-run' : ''}`}
      role="treeitem"
      aria-level={row.depth + 1}
      aria-selected={isSelected}
      aria-expanded={isGroup ? isOpen : undefined}
      style={{ paddingLeft: `${6 + row.depth * 14}px` }}
      onClick={() => (isGroup ? at.toggleGroup(row) : at.select(row.test))}
      onDblClick={() => !isGroup && does?.run([row.test])}
    >
      <span class="twist">{isGroup && <Icon name="chevron" />}</span>
      <VerdictIcon verdict={isGroup ? verdictOfGroup(row) : row.test.verdict} />
      <span class="row-title" title={isGroup ? row.file : row.test.title}>
        {isGroup ? row.title : row.test.title}
      </span>
      {!isGroup && at.projectNames.value.length > 1 && <small class="project">{row.test.project}</small>}
      {isGroup ? <small class="total">{groupLabel(row)}</small> : <small class="time">{duration(durationOf(row.test))}</small>}
      {does && (
        <>
          <span class="row-actions">
            <IconButton name="play" title="Run" disabled={does.isRunning()} onClick={event => act(event, () => does.run(tests()))} />
            <IconButton name="open" title="Open in the editor" onClick={event => act(event, () => does.open({ file, line }))} />
          </span>
          <IconButton name="eye" title={isWatched ? 'Stop watching' : 'Run when its file changes'} on={isWatched} onClick={event => act(event, () => does.watch(tests()))} />
        </>
      )}
    </div>
  );
}

function Rows({ does, empty }: { does: RowActions | undefined; empty: string | undefined }) {
  at.ticked.value;
  const box = useRef<HTMLDivElement>(null);
  const [scroll, setScroll] = useState({ top: 0, height: 800 });
  const rows = at.rows.value;
  const selectedId = at.selectedId.value;

  useEffect(() => {
    const element = box.current!;
    const look = () => setScroll({ top: element.scrollTop, height: element.clientHeight });
    const watch = new ResizeObserver(look);
    watch.observe(element);
    element.addEventListener('scroll', look, { passive: true });
    return () => watch.disconnect();
  }, []);

  useEffect(() => {
    const place = rows.findIndex(row => row.kind === 'test' && row.test.id === selectedId);
    const element = box.current!;
    if (place < 0) return;
    if (place * ROW < element.scrollTop) element.scrollTop = place * ROW - ROW;
    else if ((place + 1) * ROW > element.scrollTop + element.clientHeight) element.scrollTop = (place + 2) * ROW - element.clientHeight;
  }, [selectedId]);

  const from = Math.max(0, Math.floor(scroll.top / ROW) - SPARE);
  const to = Math.min(rows.length, Math.ceil((scroll.top + scroll.height) / ROW) + SPARE);
  return (
    <div class="rows" ref={box} role="tree" aria-label="Tests" tabIndex={0}>
      <div style={{ height: `${rows.length * ROW}px` }}>
        <div style={{ transform: `translateY(${from * ROW}px)` }}>
          {rows.slice(from, to).map(row => (
            <RowView key={row.key} row={row} does={does} />
          ))}
        </div>
      </div>
      {!rows.length && at.counts.value.total > 0 && <Empty title="No test matches">Change the filter to see more.</Empty>}
      {!at.counts.value.total && empty && <Empty title="No tests">{empty}</Empty>}
    </div>
  );
}

const CHIPS: Verdict[] = ['failed', 'flaky', 'passed', 'skipped', 'none'];

function Filters() {
  const counts = at.counts.value;
  const chosen = at.verdicts.value;
  const names = at.projectNames.value;
  const tags = at.tags.value;
  const words = at.filterText.value.split(/\s+/);
  const toggleTag = (tag: string) => {
    const rest = words.filter(word => word && word !== tag);
    at.filterText.value = (words.includes(tag) ? rest : [...rest, tag]).join(' ');
  };
  const toggleProject = (name: string) => {
    const { value } = at.projects;
    at.projects.value = value.includes(name) ? value.filter(other => other !== name) : [...value, name];
  };
  return (
    <div class="filters">
      <label class="search">
        <Icon name="search" />
        <input id="filter" type="search" placeholder="Filter: words, @tag, -without" value={at.filterText.value} onInput={event => (at.filterText.value = event.currentTarget.value)} />
        <kbd>/</kbd>
      </label>
      <div class="chips" role="group" aria-label="Results to show">
        {CHIPS.filter(verdict => counts[verdict] || chosen.has(verdict)).map(verdict => (
          <button type="button" key={verdict} class={`chip verdict-${verdict}`} aria-pressed={chosen.has(verdict)} onClick={() => at.toggleVerdict(verdict)}>
            {verdictName(verdict)} <b>{counts[verdict]}</b>
          </button>
        ))}
      </div>
      {names.length > 1 && (
        <div class="chips" role="group" aria-label="Projects to show">
          {names.map(name => (
            <button type="button" key={name} class="chip" aria-pressed={at.projects.value.includes(name)} onClick={() => toggleProject(name)}>
              {name}
            </button>
          ))}
        </div>
      )}
      {!!tags.length && (
        <div class="chips tags" role="group" aria-label="Tags to show">
          {tags.map(tag => (
            <button type="button" key={tag} class="chip tag" aria-pressed={words.includes(tag)} onClick={() => toggleTag(tag)}>
              {tag}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

export function Sidebar({ controls, footer, does, empty }: { controls?: ComponentChildren; footer: ComponentChildren; does?: RowActions; empty?: string | undefined }) {
  const drag = (event: PointerEvent) => {
    const bar = event.currentTarget as HTMLElement;
    bar.setPointerCapture(event.pointerId);
    bar.onpointermove = move => (at.sidebarWidth.value = Math.min(innerWidth - 320, Math.max(240, move.clientX)));
    bar.onpointerup = () => (bar.onpointermove = null);
  };
  return (
    <aside style={{ width: `${at.sidebarWidth.value}px` }}>
      {controls}
      <Filters />
      <Rows does={does} empty={empty} />
      <footer>{footer}</footer>
      <div class="resizer" role="separator" aria-orientation="vertical" onPointerDown={drag} />
    </aside>
  );
}
