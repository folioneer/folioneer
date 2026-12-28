import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { useAppStore } from "@/lib/store";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { accountDetailsGateway } from "../gateway";
import {
  priceHistoryBackfillErrorToI18n,
  priceHistoryBackfillOutcomeToMessage,
  priceRefreshBlockedErrorToI18n,
} from "../shared/priceMessages";

interface PriceActionsParams {
  accountId: string;
  isClosedToRecording: boolean;
}

/** What a holding's row does to its asset's prices: typed by hand or fetched, and their history
 * filled. */
export function usePriceActions({ accountId, isClosedToRecording }: PriceActionsParams) {
  const fetchAssets = useAppStore((state) => state.fetchAssets);
  const showSnackbar = useSnackbar();
  const { t } = useTranslation();

  // MKT-153/156/157 — toggle whether an asset's price is typed by hand. Calls the
  // block/unblock command, then re-reads the asset list (so the row's typed-by-hand
  // icon flips from the store, mirroring archive/unarchive) and confirms
  // with a snackbar. Errors surface via the snackbar's i18n pipeline.
  const handleTogglePriceRefreshBlocked = useCallback(
    async (assetId: string, currentlyBlocked: boolean) => {
      if (isClosedToRecording) return;
      try {
        const res = currentlyBlocked
          ? await accountDetailsGateway.unblockAssetPriceRefresh(assetId)
          : await accountDetailsGateway.blockAssetPriceRefresh(assetId);
        if (res.status === "ok") {
          await fetchAssets();
          showSnackbar(
            t(
              currentlyBlocked
                ? "mkt.typed_by_hand.success_fetched_automatically"
                : "mkt.typed_by_hand.success_typed_by_hand",
            ),
            "success",
          );
        } else {
          const msg = priceRefreshBlockedErrorToI18n(res.error);
          showSnackbar(t(msg.key, msg.vars), "error");
        }
      } catch (e) {
        logger.error("Failed to toggle price typed by hand", { error: e, assetId });
        showSnackbar(t("error.Unknown"), "error");
      }
    },
    [fetchAssets, showSnackbar, t, isClosedToRecording],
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
