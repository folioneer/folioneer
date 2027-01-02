import { ChevronDown } from "lucide-react";

interface FoldButtonProps {
  id: string;
  /** What the section it folds holds. */
  title: string;
  isOpen: boolean;
  onToggle: () => void;
}

/** The title of a section that folds, as wide as the section. */
export function FoldButton({ id, title, isOpen, onToggle }: FoldButtonProps) {
  return (
    <button
      type="button"
      id={id}
      aria-expanded={isOpen}
      onClick={onToggle}
      className="w-full flex items-center px-6 py-3 bg-m3-surface-container-high text-left hover:bg-m3-surface-container-highest"
    >
      {/* TODO-001 — the title stays in view while the section scrolls sideways */}
      <span className="sticky left-6 flex items-center gap-2">
        <ChevronDown
          size={16}
          className={`text-m3-on-surface-variant transition-transform ${isOpen ? "" : "-rotate-90"}`}
        />
        <h3 className="text-sm font-semibold text-m3-on-surface-variant uppercase tracking-wide">
          {title}
        </h3>
      </span>
    </button>
  );
}
