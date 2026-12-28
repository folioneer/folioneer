import { Combobox, ComboboxInput, ComboboxOption, ComboboxOptions } from "@headlessui/react";
import { ChevronDown } from "lucide-react";
import { useMemo, useRef } from "react";
import { useComboboxField } from "./useComboboxField";

interface ComboboxFieldProps<T extends object> {
  id: string;
  label: string;
  items: T[];
  displayKey: keyof T;
  idKey: keyof T;
  value: string;
  onChange: (id: string) => void;
  placeholder?: string;
  searchKeys?: (keyof T)[];
  error?: string;
  disabled?: boolean;
  onCreateNew?: (query: string) => void;
  /**
   * Label for the inline "create new" entry — caller-supplied (typically `t(...)`)
   * so no untranslated string ships. The entry renders only when BOTH `onCreateNew`
   * and `createLabel` are provided; there is intentionally no default (F16).
   */
  createLabel?: string;
  /** What a list with nothing to choose says: `typed` is what matched nothing, empty when there are no items. */
  emptyLabel?: (typed: string) => string;
}

const CREATE_MARKER = "@@CREATE";
const EMPTY_MARKER = "@@EMPTY";

/**
 * ComboboxField - M3 Design System Autocomplete + Dropdown field.
 *
 * Generic combobox with fuzzy search, item selection and optional inline
 * "create new" entry. Styling follows the same m3-input / m3-input-label
 * conventions as TextField and SelectField.
 *
 * @example
 * <ComboboxField
 *   id="patient"
 *   label="Patient *"
 *   items={patients}
 *   displayKey="name"
 *   idKey="id"
 *   value={patientId}
 *   onChange={setPatientId}
 *   onCreateNew={(q) => openCreatePatient(q)}
 *   createLabel={t("patient.create_new")}
 * />
 */
export function ComboboxField<T extends object>({
  id,
  label,
  items,
  displayKey,
  idKey,
  value,
  onChange,
  searchKeys,
  placeholder,
  error,
  disabled,
  onCreateNew,
  createLabel,
  emptyLabel,
}: ComboboxFieldProps<T>) {
  const { query, setQuery, filteredItems } = useComboboxField(items, displayKey, value, searchKeys);

  const labels = useMemo(
    () => new Map(items.map((item) => [String(item[idKey]), String(item[displayKey])])),
    [items, idKey, displayKey],
  );

  // The list redraws every entry when its array changes, and a caller may build its entries
  // anew at each render: the array changes only with the ids it holds.
  const offered = filteredItems.map((item) => String(item[idKey]));
  if (offered.length === 0 && emptyLabel) offered.push(EMPTY_MARKER);
  if (onCreateNew && createLabel) offered.push(CREATE_MARKER);
  const offeredKey = JSON.stringify(offered);
  const options = useMemo<string[]>(() => JSON.parse(offeredKey), [offeredKey]);

  const toCreate = useRef<string | null>(null);
  const handleChange = (selected: string | null) => {
    if (selected === null) return;
    if (selected === CREATE_MARKER) {
      toCreate.current = query;
    } else {
      onChange(selected);
      setQuery("");
    }
  };

  // On a click the list gives the focus back to the field, which opens it again: the form that
  // creates opens after that, or the list would stay open behind it.
  const handleClose = () => {
    const typed = toCreate.current;
    if (typed === null) return;
    toCreate.current = null;
    requestAnimationFrame(() => onCreateNew?.(typed));
  };

  const inputClassName = [
    "m3-input w-full pr-10",
    error ? "border-m3-error" : "",
    disabled ? "opacity-50 cursor-not-allowed" : "",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="m3-input-label">
        {label}
      </label>

      {/* HeadlessUI owns the open/close state (opened on focus via `immediate`). `virtual` draws
          the entries in sight only: several hundred open without a visible delay. The list's
          height cuts an entry, which tells that more follow. */}
      <Combobox
        immediate
        disabled={disabled}
        value={labels.has(value) ? value : null}
        onChange={handleChange}
        onClose={handleClose}
        virtual={{ options, disabled: (option) => option === EMPTY_MARKER }}
      >
        <div className="relative group">
          <ComboboxInput
            id={id}
            className={inputClassName}
            displayValue={(chosen: string | null) =>
              query || (chosen === null ? "" : (labels.get(chosen) ?? ""))
            }
            onChange={(e) => setQuery(e.target.value)}
            placeholder={placeholder}
            autoComplete="off"
          />
          <div className="absolute right-3 top-1/2 -translate-y-1/2 pointer-events-none text-m3-on-surface-variant group-focus-within:text-m3-primary transition-colors">
            <ChevronDown size={20} />
          </div>

          {/* Above a `Dialog` (z-100), as DateField's calendar is. */}
          {options.length > 0 && (
            <ComboboxOptions
              anchor={{ to: "bottom start", gap: "4px" }}
              className="z-200 w-(--input-width) bg-m3-surface border border-m3-outline/20 shadow-elevation-3 rounded-lg py-1 overflow-auto [--anchor-max-height:--spacing(52)]"
            >
              {({ option }: { option: string }) =>
                option === EMPTY_MARKER ? (
                  <ComboboxOption
                    value={option}
                    disabled
                    className="w-full px-4 py-2 text-sm text-m3-on-surface-variant"
                  >
                    {emptyLabel?.(items.length === 0 ? "" : query)}
                  </ComboboxOption>
                ) : option === CREATE_MARKER ? (
                  <ComboboxOption
                    value={option}
                    className="w-full px-4 py-2 text-sm font-medium text-m3-primary cursor-pointer border-t border-m3-outline/10 data-focus:bg-m3-primary/10"
                  >
                    {createLabel}
                  </ComboboxOption>
                ) : (
                  <ComboboxOption
                    value={option}
                    className="w-full px-4 py-2 text-sm text-m3-on-surface cursor-pointer data-focus:bg-m3-primary/10 data-focus:text-m3-primary"
                  >
                    {labels.get(option)}
                  </ComboboxOption>
                )
              }
            </ComboboxOptions>
          )}
        </div>
      </Combobox>

      {error && (
        <p id={`${id}-error`} className="text-xs text-m3-error mt-1 ml-1">
          {error}
        </p>
      )}
    </div>
  );
}
