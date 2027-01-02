import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { accountDetailsGateway } from "../gateway";
import { useTogglePriceSource } from "../price_history/useTogglePriceSource";
import {
  priceHistoryBackfillErrorToI18n,
  priceHistoryBackfillOutcomeToMessage,
} from "../shared/priceMessages";

interface PriceActionsParams {
  accountId: string;
  isClosedToRecording: boolean;
}

/** What a holding's row does to its asset's prices: typed by hand or fetched, and their history
 * filled. */
export function usePriceActions({ accountId, isClosedToRecording }: PriceActionsParams) {
  const showSnackbar = useSnackbar();
  const { t } = useTranslation();

  const togglePriceSource = useTogglePriceSource();
  const handleTogglePriceRefreshBlocked = useCallback(
    async (assetId: string, currentlyBlocked: boolean) => {
      if (isClosedToRecording) return;
      await togglePriceSource(assetId, currentlyBlocked);
    },
    [togglePriceSource, isClosedToRecording],
  );

  // MKT-190/197 — fill a holding's price history over the held period, then report
  // the outcome. Several holdings may run at once; each row reads its own flag.
  // reviewer-frontend FP: no data.retry() — the backfill publishes AssetPriceUpdated when it writes, and useAccountDetails re-fetches on it (MKT-194, MKT-036) — see PR #145
  const [backfillingAssetIds, setBackfillingAssetIds] = useState<string[]>([]);
  const handleBackfillPriceHistory = useCallback(
    async (assetId: string) => {
      if (isClosedToRecording) return;
      setBackfillingAssetIds((running) => [...running, assetId]);
      try {
        const res = await accountDetailsGateway.backfillHoldingPriceHistory(accountId, assetId);
        if (res.status === "ok") {
          const message = priceHistoryBackfillOutcomeToMessage(res.data);
          showSnackbar(t(message.key, message.vars), message.variant);
        } else {
          const msg = priceHistoryBackfillErrorToI18n(res.error);
          showSnackbar(t(msg.key, msg.vars), "error");
        }
      } catch (e) {
        logger.error("Failed to backfill price history", { error: e, assetId });
        showSnackbar(t("error.Unknown"), "error");
      } finally {
        setBackfillingAssetIds((running) => running.filter((id) => id !== assetId));
      }
    },
    [accountId, isClosedToRecording, showSnackbar, t],
  );

  return { handleTogglePriceRefreshBlocked, backfillingAssetIds, handleBackfillPriceHistory };
}
