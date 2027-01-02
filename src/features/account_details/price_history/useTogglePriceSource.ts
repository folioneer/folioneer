import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { useAppStore } from "@/lib/store";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { accountDetailsGateway } from "../gateway";
import { priceRefreshBlockedErrorToI18n } from "../shared/priceMessages";

/** MKT-150 — chooses whether an asset's price is fetched or typed by hand. */
export function useTogglePriceSource() {
  const fetchAssets = useAppStore((state) => state.fetchAssets);
  const showSnackbar = useSnackbar();
  const { t } = useTranslation();

  // MKT-156/157 — toggle whether an asset's price is typed by hand. Calls the
  // block/unblock command, then re-reads the asset list (so the row's typed-by-hand
  // icon flips from the store, mirroring archive/unarchive) and confirms
  // with a snackbar. Errors surface via the snackbar's i18n pipeline.
  return useCallback(
    async (assetId: string, currentlyBlocked: boolean) => {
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
    [fetchAssets, showSnackbar, t],
  );
}
