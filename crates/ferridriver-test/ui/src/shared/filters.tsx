import type { Verdict } from '../model';
import { Checkbox } from '../parts/choice';
import { classes } from '../parts/classes';
import { Menu } from '../parts/menu';
import { Search } from '../parts/search';
import { verdictClass, verdictName } from '../parts/verdict';
import * as at from './browse';

type PickProps = {
  name: string;
  items: string[];
  chosen: string[];
  toggle: (item: string) => void;
};

const labelOf = (name: string, chosen: string[]) => {
  if (chosen.length > 1) return `${name} (${chosen.length})`;
  return chosen[0] ?? name;
};

/** A list to tick from, for what there can be many of. */
const Pick = ({ name, items, chosen, toggle }: PickProps) => (
  <Menu label={labelOf(name, chosen)} name={name} isList isChanged={!!chosen.length}>
    {items.map(item => (
      <Checkbox key={item} isOn={chosen.includes(item)} onChange={() => toggle(item)}>
        {item}
      </Checkbox>
    ))}
  </Menu>
);

const CHIPS: Verdict[] = ['failed', 'flaky', 'passed', 'skipped', 'none'];

/** How many tests came to what, each to show only those. */
function VerdictChips() {
  const counts = at.filteredCounts.value;
  const chosen = at.verdicts.value;
  const chips = CHIPS.filter(verdict => counts[verdict] || chosen.has(verdict));
  if (!chips.length) return null;
  return (
    <fieldset class="chips" aria-label="Filters">
      {chips.map(verdict => (
        <button
          type="button"
          key={verdict}
          class={classes('chip', verdictClass(verdict))}
          aria-pressed={chosen.has(verdict)}
          onClick={() => at.toggleVerdict(verdict)}
        >
          {verdictName(verdict)} <b>{counts[verdict]}</b>
        </button>
      ))}
    </fieldset>
  );
}

export function Filters() {
  const projects = at.projectNames.value;
  const tags = at.tags.value;
  return (
    <div class="filters">
      <div class="filter-line">
        <Search
          id="filter"
          label="Filter"
          hint="Words that all have to match, @tag for a tag, -word to leave out"
          shortcut="/"
          value={at.filterText.value}
          onChange={text => (at.filterText.value = text)}
        />
        {projects.length > 1 && (
          <Pick name="Projects" items={projects} chosen={at.chosenProjects.value} toggle={at.toggleProject} />
        )}
        {!!tags.length && <Pick name="Tags" items={tags} chosen={at.chosenTags.value} toggle={at.toggleTag} />}
      </div>
      <VerdictChips />
    </div>
  );
}
