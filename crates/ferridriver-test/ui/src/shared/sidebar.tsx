import type { ComponentChildren, TargetedKeyboardEvent, TargetedPointerEvent } from 'preact';

import { casesOf, type Group } from '../tree';
import * as at from './browse';
import { Filters } from './filters';
import { plural } from './format';
import { type RowActions, Rows } from './rows';

const countCases = (groups: Group[]): number =>
  groups.reduce((sum, group) => sum + casesOf(group.tests).length + countCases(group.groups), 0);

/** How many tests are on show, and in how many projects. */
function Total() {
  const projects = at.projectNames.value.length;
  return (
    <>
      {plural(countCases(at.tree.value.files), 'test')}
      {projects > 1 && ` in ${projects} projects`}
    </>
  );
}

const NARROWEST = 260;
/** So much is left for what is beside it. */
const BESIDE = 320;

const setWidth = (width: number) => {
  at.sidebarWidth.value = Math.min(innerWidth - BESIDE, Math.max(NARROWEST, width));
};

const STEP = 20;

function resizeByKey(event: TargetedKeyboardEvent<HTMLElement>) {
  const by = { ArrowLeft: -STEP, ArrowRight: STEP }[event.key];
  if (!by) return;
  setWidth(at.sidebarWidth.value + by);
  event.preventDefault();
  event.stopPropagation();
}

/** Follow the pointer with the width until it is let go. */
function resize(event: TargetedPointerEvent<HTMLElement>) {
  const bar = event.currentTarget;
  bar.setPointerCapture(event.pointerId);
  bar.onpointermove = ({ clientX }) => setWidth(clientX);
  bar.onpointerup = () => {
    bar.onpointermove = null;
  };
}

type SidebarProps = {
  /** What is above the filter. */
  controls: ComponentChildren;
  /** What to say below in place of how many tests there are. */
  status?: string | undefined;
  does?: RowActions;
  empty?: string | undefined;
};

export const Sidebar = ({ controls, status, does, empty }: SidebarProps) => (
  <aside style={{ width: `${at.sidebarWidth.value}px` }}>
    {controls}
    <Filters />
    <Rows does={does} empty={empty} />
    <footer>{status ?? <Total />}</footer>
    <div
      class="resizer"
      role="separator"
      aria-orientation="vertical"
      aria-label="Width of the list"
      aria-valuenow={at.sidebarWidth.value}
      tabIndex={0}
      onPointerDown={resize}
      onKeyDown={resizeByKey}
    />
  </aside>
);
