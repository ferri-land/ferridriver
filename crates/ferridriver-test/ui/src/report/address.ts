// Where the reader is stands in the address of the page, so that a link leads there.

import { effect } from '@preact/signals';

import type { Verdict } from '../model';
import { filterText, projects, selectedId, verdicts, type View, view } from '../shared/browse';

const VIEWS: View[] = ['tests', 'speedboard', 'timeline', 'imports'];
const VERDICTS: Verdict[] = ['passed', 'failed', 'flaky', 'skipped', 'none'];

function restore() {
  const at = new URLSearchParams(location.hash.slice(1));
  const status = at.get('status')?.split(',') ?? [];
  filterText.value = at.get('q') ?? '';
  verdicts.value = new Set(VERDICTS.filter(verdict => status.includes(verdict)));
  projects.value = at.getAll('project');
  view.value = VIEWS.find(view => view === at.get('view')) ?? 'tests';
  selectedId.value = at.get('test') ?? undefined;
}

function write() {
  const at = new URLSearchParams();
  if (filterText.value) at.set('q', filterText.value);
  if (verdicts.value.size) at.set('status', [...verdicts.value].join(','));
  for (const name of projects.value) at.append('project', name);
  if (view.value !== 'tests') at.set('view', view.value);
  if (selectedId.value) at.set('test', selectedId.value);
  const hash = at.toString();
  if (hash === location.hash.slice(1)) return;
  history.replaceState(null, '', hash ? `#${hash}` : location.pathname + location.search);
}

/** Go where the address says, and have it say where the reader goes. */
export function followAddress() {
  restore();
  addEventListener('hashchange', restore);
  effect(write);
}
