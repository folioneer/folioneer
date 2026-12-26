interface CompactOption<T extends string> {
  label: string;
  value: T;
}

interface CompactSelectProps<T extends string> {
  /** F25 — stable id of the list, targetable from E2E. */
  id: string;
  /** Read by a screen reader and shown as the hint: the list carries no visible label. */
  label: string;
  value: T;
  options: CompactOption<T>[];
  /** Options shown last, under a label of their own; nothing when there is none. */
  group?: { label: string; options: CompactOption<T>[] };
  onChange: (value: T) => void;
}

/** A drop-down list without a visible label, for a header. */
export function CompactSelect<T extends string>({
  id,
  label,
  value,
  options,
  group,
  onChange,
}: CompactSelectProps<T>) {
  const entries = (listed: CompactOption<T>[]) =>
    listed.map((option) => (
      <option key={option.value} value={option.value}>
        {option.label}
      </option>
    ));

  return (
    <>
      <label htmlFor={id} className="sr-only">
        {label}
      </label>
      <select
        id={id}
        className="w-full rounded-lg bg-m3-surface-container-high px-3 py-1.5 text-sm text-m3-on-surface"
        value={value}
        aria-label={label}
        title={label}
        onChange={(event) => onChange(event.target.value as T)}
      >
        {entries(options)}
        {group && group.options.length > 0 && (
          <optgroup label={group.label}>{entries(group.options)}</optgroup>
        )}
      </select>
    </>
  );
}
