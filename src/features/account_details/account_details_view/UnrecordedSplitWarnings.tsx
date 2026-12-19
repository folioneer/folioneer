import { AlertTriangle } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { UnrecordedSplit } from "@/bindings";
import { LinkButton } from "@/ui/components/button/LinkButton";
import { formatIsoDateMedium } from "@/ui/format/date";
import type { SplitTarget } from "../shared/types";

interface UnrecordedSplitWarningsProps {
  assetId: string;
  splits: UnrecordedSplit[];
  /** Opens the split form filled with a warning's split; absent where the split action is
   *  hidden (a past date, an archived asset). */
  onRecord?: (assetId: string, prefill?: SplitTarget["prefill"]) => void;
  /** Marks a warning's split as handled in the account; absent where the split action is
   *  hidden, as the mock says. */
  onMark?: (assetId: string, date: string) => void;
}

/** The id of a warning's sentence: its actions are described by it, each naming its split. */
const labelId = (assetId: string, date: string) =>
  `holding-unrecorded-split-label-${assetId}-${date}`;

/**
 * Each reported split the account has not recorded, with its two ways out (mock #878): the
 * split form filled with it, and the mark that says it is handled (MKT-235). Nothing is
 * recorded automatically.
 */
export function UnrecordedSplitWarnings({
  assetId,
  splits,
  onRecord,
  onMark,
}: UnrecordedSplitWarningsProps) {
  const { t, i18n } = useTranslation();
  return (
    <>
      {splits.map((split) => (
        <span
          key={split.date}
          id={`holding-unrecorded-split-${assetId}-${split.date}`}
          className="flex flex-col text-xs text-m3-warning"
        >
          <span id={labelId(assetId, split.date)} className="flex items-center gap-1">
            <AlertTriangle size={12} className="shrink-0" aria-hidden="true" />
            {t("mkt.unrecorded_split.row_label", {
              new: split.new,
              old: split.old,
              date: formatIsoDateMedium(split.date, i18n.language),
            })}
          </span>
          {(onRecord || onMark) && (
            <span className="flex items-center gap-1 pl-4 whitespace-nowrap">
              {onRecord && (
                <LinkButton
                  id={`action-record-unrecorded-split-${assetId}-${split.date}`}
                  aria-describedby={labelId(assetId, split.date)}
                  onClick={() =>
                    onRecord(assetId, { date: split.date, new: split.new, old: split.old })
                  }
                >
                  {t("mkt.unrecorded_split.action_record")}
                </LinkButton>
              )}
              {onRecord && onMark && (
                <span aria-hidden="true" className="text-m3-on-surface-variant">
                  ·
                </span>
              )}
              {onMark && (
                <LinkButton
                  id={`action-dismiss-unrecorded-split-${assetId}-${split.date}`}
                  aria-describedby={labelId(assetId, split.date)}
                  onClick={() => onMark(assetId, split.date)}
                >
                  {t("mkt.unrecorded_split.action_mark")}
                </LinkButton>
              )}
            </span>
          )}
        </span>
      ))}
    </>
  );
}
