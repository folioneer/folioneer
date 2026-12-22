import { type KeyboardEvent, useRef } from "react";

interface TabListProps<T extends string> {
  /** Each tab's id is `{id}-{value}`, and the panel it shows `{id}-panel`. */
  id: string;
  /** Already translated. */
  label: string;
  tabs: readonly { value: T; label: string }[];
  selected: T;
  onSelect: (value: T) => void;
}

/** Tabs in a row that wraps: one in the tab order, the arrow keys going from one to the next. */
export function TabList<T extends string>({
  id,
  label,
  tabs,
  selected,
  onSelect,
}: TabListProps<T>) {
  const list = useRef<HTMLDivElement>(null);

  const goTo = (index: number) => {
    const position = (index + tabs.length) % tabs.length;
    const tab = tabs[position];
    if (!tab) return;
    onSelect(tab.value);
    list.current?.querySelectorAll<HTMLButtonElement>('[role="tab"]')[position]?.focus();
  };

  const handleKeyDown = (event: KeyboardEvent, index: number) => {
    const target = {
      ArrowRight: index + 1,
      ArrowLeft: index - 1,
      Home: 0,
      End: tabs.length - 1,
    }[event.key];
    if (target === undefined) return;
    event.preventDefault();
    goTo(target);
  };

  return (
    <div ref={list} id={id} role="tablist" aria-label={label} className="flex flex-wrap gap-2">
      {tabs.map((tab, index) => (
        <button
          key={tab.value}
          type="button"
          role="tab"
          id={`${id}-${tab.value}`}
          aria-selected={tab.value === selected}
          aria-controls={`${id}-panel`}
          tabIndex={tab.value === selected ? 0 : -1}
          onClick={() => onSelect(tab.value)}
          onKeyDown={(event) => handleKeyDown(event, index)}
          className={`rounded-xl px-3 py-1 text-sm transition-colors ${
            tab.value === selected
              ? "bg-m3-primary-container text-m3-on-primary-container"
              : "bg-m3-surface-container text-m3-on-surface hover:bg-m3-on-surface/10"
          }`}
        >
          {tab.label}
        </button>
      ))}
    </div>
  );
}
