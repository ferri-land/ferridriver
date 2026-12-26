export type Tab = { id: string; title: string; count?: number; isBad?: boolean };

type TabsProps = { tabs: Tab[]; current: string; onSelect: (id: string) => void };

const tabId = (id: string) => `tab-${id}`;

export function Tabs({ tabs, current, onSelect }: TabsProps) {
  const onKeyDown = (event: KeyboardEvent) => {
    const by = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!by) return;
    const at = tabs.findIndex(tab => tab.id === current);
    const next = tabs[(at + by + tabs.length) % tabs.length]!;
    onSelect(next.id);
    event.preventDefault();
    event.stopPropagation();
    document.getElementById(tabId(next.id))?.focus();
  };
  return (
    <div class="tabs" role="tablist" onKeyDown={onKeyDown}>
      {tabs.map(({ id, title, count, isBad }) => (
        <button
          type="button"
          role="tab"
          id={tabId(id)}
          key={id}
          aria-selected={id === current}
          tabIndex={id === current ? 0 : -1}
          onClick={() => onSelect(id)}
        >
          {title}
          {!!count && <span class={isBad ? 'count bad' : 'count'}>{count}</span>}
        </button>
      ))}
    </div>
  );
}
