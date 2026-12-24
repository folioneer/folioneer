interface ChoiceChipProps {
  id: string;
  /** Already translated: the chip renders text, never a key. */
  label: string;
  chosen: boolean;
  onChoose: () => void;
}

/** One of several choices shown side by side, the chosen one in the primary colours. */
export function ChoiceChip({ id, label, chosen, onChoose }: ChoiceChipProps) {
  return (
    <button
      type="button"
      id={id}
      aria-pressed={chosen}
      onClick={onChoose}
      className={`rounded-xl px-3 py-1 text-sm transition-colors ${
        chosen
          ? "bg-m3-primary-container text-m3-on-primary-container"
          : "bg-m3-surface-container text-m3-on-surface hover:bg-m3-on-surface/10"
      }`}
    >
      {label}
    </button>
  );
}
