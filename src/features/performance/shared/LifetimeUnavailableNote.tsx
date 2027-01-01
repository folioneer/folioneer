import { useTranslation } from "react-i18next";
import type { I18nMessage } from "@/ui/format/i18n";
import { PerformanceNote } from "./PerformanceNote";

interface LifetimeUnavailableNoteProps {
  /** Why the lifetime metrics are absent (PRF-088); nothing renders when null. */
  note: I18nMessage | null;
  /** Base of the element id, so two pages never emit colliding ids. */
  idPrefix: string;
}

/** PRF-088 — a persistent note above the performance table naming why lifetime metrics are absent. */
export function LifetimeUnavailableNote({ note, idPrefix }: LifetimeUnavailableNoteProps) {
  const { t } = useTranslation();
  if (note === null) return null;
  return <PerformanceNote id={`${idPrefix}-lifetime-note`} text={t(note.key, note.vars)} />;
}
