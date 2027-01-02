import { useTranslation } from "react-i18next";
import type { UnrecordedSplit } from "@/bindings";
import { WarningChip } from "@/ui/components/chip/WarningChip";
import { HoverDetail } from "@/ui/components/hover/HoverDetail";
import { formatIsoDateMedium } from "@/ui/format/date";

interface UnrecordedSplitChipProps {
  assetId: string;
  splits: UnrecordedSplit[];
}

/**
 * MKT-233 — a holding with a reported split its account has not recorded says so in a word;
 * each split is read on hover, and answered in the row's list.
 */
export function UnrecordedSplitChip({ assetId, splits }: UnrecordedSplitChipProps) {
  const { t, i18n } = useTranslation();
  if (splits.length === 0) return null;
  const detail = splits
    .map((split) =>
      t("mkt.unrecorded_split.row_label", {
        new: split.new,
        old: split.old,
        date: formatIsoDateMedium(split.date, i18n.language),
      }),
    )
    .join("\n");
  return (
    <HoverDetail id={`holding-unrecorded-split-detail-${assetId}`} detail={detail}>
      <WarningChip
        id={`holding-unrecorded-split-${assetId}`}
        label={t("mkt.unrecorded_split.chip")}
      />
    </HoverDetail>
  );
}
