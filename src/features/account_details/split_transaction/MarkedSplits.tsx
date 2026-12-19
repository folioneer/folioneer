import { RotateCcw } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { UnrecordedSplit } from "@/bindings";
import { Button } from "@/ui/components/button/Button";
import { formatIsoDateMedium } from "@/ui/format/date";
import { useMarkedSplits } from "./useMarkedSplits";

interface MarkedSplitsProps {
  accountId: string;
  assetId: string;
  /** The holding's reported splits marked as handled in the account, oldest first. */
  marks: UnrecordedSplit[];
  onRestored: () => void;
}

/**
 * The split form's top section (mock #878): each reported split marked as handled in the
 * account, with the action that shows its warning again (MKT-236). Absent when none is marked
 * and nothing was refused.
 */
export function MarkedSplits({ accountId, assetId, marks, onRestored }: MarkedSplitsProps) {
  const { t, i18n } = useTranslation();
  const { restore, restoringDate, error } = useMarkedSplits({ accountId, assetId, onRestored });

  // A refusal stays said once its split has left the list (MKT-237).
  if (marks.length === 0 && !error) return null;

  return (
    <section
      id="split-trx-marked-splits"
      className="flex flex-col gap-1 rounded-xl bg-m3-surface-container px-4 py-3"
    >
      <h3 className="text-xs font-medium text-m3-on-surface-variant">
        {t("mkt.marked_split.title")}
      </h3>
      {marks.map((mark) => (
        <div
          key={mark.date}
          id={`split-trx-marked-split-${mark.date}`}
          className="flex items-center justify-between gap-3 text-sm text-m3-on-surface"
        >
          <span>
            {t("mkt.marked_split.row_label", {
              new: mark.new,
              old: mark.old,
              date: formatIsoDateMedium(mark.date, i18n.language),
            })}
          </span>
          <Button
            id={`split-trx-restore-split-mark-${mark.date}`}
            variant="secondary"
            size="sm"
            icon={<RotateCcw size={14} />}
            loading={restoringDate === mark.date}
            disabled={restoringDate !== null}
            onClick={() => restore(mark.date)}
          >
            {t("mkt.marked_split.action_restore")}
          </Button>
        </div>
      ))}
      {error && (
        <p id="split-trx-marked-splits-error" role="alert" className="text-xs text-m3-error">
          {t(error.key)}
        </p>
      )}
    </section>
  );
}
