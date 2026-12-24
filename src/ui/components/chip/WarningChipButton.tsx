import { AlertTriangle, ChevronRight } from "lucide-react";

interface WarningChipButtonProps {
  id: string;
  /** Already translated: the chip renders text, never a key. */
  label: string;
  /** Opens the dialog that details the warning. */
  onOpen: () => void;
}

/** A `WarningChip` that opens the detail of its warning: a button, with a chevron. */
export function WarningChipButton({ id, label, onOpen }: WarningChipButtonProps) {
  return (
    <button
      type="button"
      id={id}
      aria-haspopup="dialog"
      onClick={onOpen}
      className="inline-flex items-center gap-1 whitespace-nowrap rounded-full bg-m3-warning-container px-2.5 py-1 text-xs font-medium text-m3-on-warning-container transition hover:brightness-95"
    >
      <AlertTriangle size={12} aria-hidden="true" />
      {label}
      <ChevronRight size={12} aria-hidden="true" />
    </button>
  );
}
