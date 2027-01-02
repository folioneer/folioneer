import { SortIcon } from "../SortIcon";

interface SortButtonProps {
  id: string;
  /** The column's name. */
  label: string;
  /** How the table is sorted by this column; null when another one sorts it. */
  direction: "asc" | "desc" | null;
  onClick: () => void;
  className?: string;
}

/** A column's name that sorts its table, in a header that carries `aria-sort`. */
export function SortButton({ id, label, direction, onClick, className = "" }: SortButtonProps) {
  return (
    <button
      type="button"
      id={id}
      onClick={onClick}
      className={`flex w-full cursor-pointer items-center uppercase tracking-wider focus-visible:outline-2 focus-visible:outline-m3-primary ${className}`}
    >
      {label}
      <SortIcon active={direction !== null} direction={direction} />
    </button>
  );
}
