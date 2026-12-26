import { useState } from 'preact/hooks';

import type { Load, Loads } from '../model';
import { StackedBar } from '../parts/bar';
import { type Option, Segments } from '../parts/choice';
import { Empty } from '../parts/empty';
import { fineDuration, plural } from './format';

type Phase = { title: string; tone: string; of: (load: Load) => number };

const PHASES: Phase[] = [
  { title: 'Transform', tone: 'phase-transform', of: load => load.transformMs },
  { title: 'Compile', tone: 'phase-bytecode', of: load => load.bytecodeMs },
  { title: 'Run', tone: 'phase-evaluate', of: load => load.evaluateMs },
];

const took = (load: Load) => PHASES.reduce((sum, { of }) => sum + of(load), 0);

type Kind = 'files' | 'packages' | 'slowest';

const KINDS: Option<Kind>[] = [
  { value: 'files', title: 'Test files' },
  { value: 'packages', title: 'Packages' },
  { value: 'slowest', title: 'Modules' },
];

const EXPLAINED: Record<Kind, string> = {
  files: 'Each file with everything it imports. A module that several files import counts for each of them.',
  packages: 'Each package from node_modules, without its own dependencies.',
  slowest: 'Each module alone, without what it imports.',
};

function summaryOf({ modules, cached, compileMs, evaluateMs }: Loads) {
  const took = `${plural(modules, 'module')} loaded in ${fineDuration(compileMs + evaluateMs)}`;
  const parts = `${fineDuration(compileMs)} to compile, ${fineDuration(evaluateMs)} to run`;
  const before = cached && `${cached === modules ? 'All' : cached} were compiled in an earlier run.`;
  return `${took}: ${parts}. ${before || ''}`.trim();
}

const aboutOf = ({ importedBy, modules }: Load) => {
  if (importedBy) return `from ${importedBy}`;
  return modules > 1 ? plural(modules, 'module') : '';
};

type LoadRowProps = { load: Load; most: number };

function LoadRow({ load, most }: LoadRowProps) {
  const label = PHASES.map(({ title, of }) => `${title} ${fineDuration(of(load))}`).join(', ');
  return (
    <div class="load" title={label}>
      <span class="speed-title">
        {load.name}
        <small>{aboutOf(load)}</small>
      </span>
      <StackedBar
        label={label}
        portions={PHASES.map(({ title, tone, of }) => ({ name: title, tone, share: of(load) / most }))}
      />
      <span class="time">{fineDuration(took(load))}</span>
    </div>
  );
}

/** A row that opens to what it is made of, if it is of more than itself. */
function LoadItem({ load, most }: LoadRowProps) {
  if (!load.parts?.length) return <LoadRow load={load} most={most} />;
  return (
    <details>
      <summary>
        <LoadRow load={load} most={most} />
      </summary>
      {load.parts.map(part => (
        <LoadRow key={part.name} load={part} most={most} />
      ))}
    </details>
  );
}

const Legend = () => (
  <span class="legend">
    {PHASES.map(({ title, tone }) => (
      <span key={tone}>
        <i class={tone} /> {title}
      </span>
    ))}
  </span>
);

type ImportsProps = { loads: Loads };

/** What the test files import, and how long that takes. */
export function Imports({ loads }: ImportsProps) {
  const [kind, setKind] = useState<Kind>('files');
  const shown = loads[kind];
  const most = Math.max(...shown.map(took), Number.EPSILON);
  return (
    <div class="board">
      <h2 class="board-title">{summaryOf(loads)}</h2>
      <div class="imports-bar">
        <Segments label="Show" value={kind} options={KINDS} onChange={setKind} />
        <Legend />
      </div>
      <p class="note">{EXPLAINED[kind]}</p>
      <ol class="speed">
        {shown.map(load => (
          <li key={load.name}>
            <LoadItem load={load} most={most} />
          </li>
        ))}
      </ol>
      {!shown.length && <Empty title="No packages">The test files import only modules of the project.</Empty>}
    </div>
  );
}
