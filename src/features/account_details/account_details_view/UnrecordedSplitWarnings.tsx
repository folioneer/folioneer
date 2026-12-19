import { AlertTriangle } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { UnrecordedSplit } from "@/bindings";
import { formatIsoDateMedium } from "@/ui/format/date";
import type { SplitTarget } from "../shared/types";

interface UnrecordedSplitWarningsProps {
  assetId: string;
  splits: UnrecordedSplit[];
  /** Opens the split form filled with a warning's split; absent where the split action is
   *  hidden (a past date, an archived asset). */
  onRecord?: (assetId: string, prefill?: SplitTarget["prefill"]) => void;
}

/**
 * MKT-233 — each split the provider reports that the account has not recorded; MKT-234 —
 * with a shortcut to record it; nothing is recorded automatically.
 */
export function UnrecordedSplitWarnings({
  assetId,
  splits,
  onRecord,
}: UnrecordedSplitWarningsProps) {
  const { t, i18n } = useTranslation();
  return (
    <>
      {splits.map((split) => (
        <span
          key={split.date}
          id={`holding-unrecorded-split-${assetId}-${split.date}`}
          className="flex items-center gap-1 text-xs text-m3-warning"
        >
          <AlertTriangle size={12} className="shrink-0" aria-hidden="true" />
          {t("mkt.unrecorded_split.row_label", {
            new: split.new,
            old: split.old,
            date: formatIsoDateMedium(split.date, i18n.language),
          })}
          {onRecord && (
            <button
              type="button"
              id={`action-record-unrecorded-split-${assetId}-${split.date}`}
              onClick={() =>
                onRecord(assetId, { date: split.date, new: split.new, old: split.old })
              }
              className="ml-1 text-m3-primary underline-offset-2 hover:underline focus:outline-none focus-visible:rounded-sm focus-visible:ring-2 focus-visible:ring-m3-primary"
            >
              {t("mkt.unrecorded_split.action_record")}
            </button>
          )}
        </span>
      ))}
    </>
  );
}
