import { useCallback, useMemo } from "react";
import { useTranslation } from "react-i18next";
import type { FractionView, RecordSplitDTO, SplitError } from "@/bindings";
import { logger } from "@/lib/logger";
import { quoting, type ShownText } from "@/lib/shownFigures";
import { useLatestCheck } from "@/ui/hooks/useLatestCheck";
import { accountDetailsGateway } from "../gateway";
import { useFractionPart } from "../shared/fraction/useFractionPart";
import { fractionHeldMessage, fractionSoldMessage } from "../shared/fractionMessages";
import { fractionRefusalToI18n } from "../shared/recordingErrors";
import { splitFractionErrorToI18n } from "./presenter";

interface UseSplitFractionProps {
  accountId: string;
  assetId: string;
  /** The split's date. */
  date: string;
  /** The factor the split's check gave; null until it checks out. */
  factorMicro: number | null;
  isEditMode: boolean;
}

/** FRA-024 — a fraction sold for cash with the split, when recording (a correction carries none). */
export function useSplitFraction({
  accountId,
  assetId,
  date,
  factorMicro,
  isEditMode,
}: UseSplitFractionProps) {
  const { t } = useTranslation();
  const fraction = useFractionPart(date);
  const withFraction = !isEditMode && fraction.data.sold;
  // FRA-025 — the core previews the Fraction once the split itself checks out.
  const fractionRequest = useMemo<RecordSplitDTO | null>(
    () =>
      withFraction && factorMicro !== null && fraction.dto
        ? {
            account_id: accountId,
            asset_id: assetId,
            date: date,
            factor: factorMicro,
            note: null,
            fraction: fraction.dto,
          }
        : null,
    [withFraction, factorMicro, fraction.dto, accountId, assetId, date],
  );
  const logFractionFailure = useCallback(
    (cause: unknown) => logger.error("Failed to preview the split's fraction", { error: cause }),
    [],
  );
  const fractionCheck = useLatestCheck<RecordSplitDTO, FractionView | null, SplitError>(
    fractionRequest,
    accountDetailsGateway.previewSplitFraction,
    logFractionFailure,
  );
  const fractionRefusal = fractionCheck.error
    ? fractionRefusalToI18n(fractionCheck.error, splitFractionErrorToI18n)
    : null;

  /** FRA-025 — the Fraction's summary lines, for the asset named `asset`. */
  const fractionSummary = useCallback(
    (asset: string, currency: string, locale: string): ShownText[] => {
      const view = fractionCheck.data;
      if (!withFraction || !view) return [];
      return [
        quoting((quantity) => {
          const sold = fractionSoldMessage(view, asset, currency, locale, quantity);
          const held = fractionHeldMessage(view, asset);
          return `${t(sold.key, sold.vars)} ${t(held.key, held.vars)}`;
        }),
      ];
    },
    [fractionCheck.data, withFraction, t],
  );

  return { fraction, withFraction, fractionCheck, fractionRefusal, fractionSummary };
}
