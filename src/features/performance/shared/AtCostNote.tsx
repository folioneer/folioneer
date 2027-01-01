import { useTranslation } from "react-i18next";
import { sortedByName } from "@/ui/format/choiceOptions";
import { namedAssets } from "./namedAssets";
import { PerformanceNote } from "./PerformanceNote";
import type { PeriodRowViewModel } from "./presenter";

interface AtCostNoteProps {
  /** The periods shown. */
  rows: Pick<PeriodRowViewModel, "atCost">[];
  /** Base of the element id, so two pages never emit colliding ids. */
  idPrefix: string;
}

/** PRF-028 — says once, above the table, which holdings its periods count at their cost. */
export function AtCostNote({ rows, idPrefix }: AtCostNoteProps) {
  const { t, i18n } = useTranslation();
  const names = new Set(rows.flatMap((row) => row.atCost));
  if (names.size === 0) return null;
  const sorted = sortedByName([...names], (name) => name, i18n.language);
  return (
    <PerformanceNote
      id={`${idPrefix}-at-cost-note`}
      text={t("account_performance.at_cost_note", namedAssets(sorted, i18n.language))}
    />
  );
}
