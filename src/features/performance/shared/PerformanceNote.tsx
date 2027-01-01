import { Info } from "lucide-react";

interface PerformanceNoteProps {
  id: string;
  /** Already translated. */
  text: string;
}

/** What the performance table below it does not tell by itself. */
export function PerformanceNote({ id, text }: PerformanceNoteProps) {
  return (
    <div
      id={id}
      role="note"
      className="flex items-start gap-3 rounded-2xl bg-m3-surface-container-high px-4 py-3 text-sm text-m3-on-surface"
    >
      <Info size={18} className="mt-0.5 shrink-0 text-m3-primary" aria-hidden="true" />
      <p>{text}</p>
    </div>
  );
}
