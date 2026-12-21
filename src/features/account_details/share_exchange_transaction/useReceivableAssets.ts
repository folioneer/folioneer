import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { accountDetailsGateway } from "../gateway";
import type { ReceivableAsset } from "./useShareExchange";

/**
 * The assets a share exchange can bring in, as the core lists them (every asset but the Cash
 * Assets); the core refuses the asset given up and an archived one (SHX-010, F32). Read again
 * when an asset is added, created from the form included. Nothing is read when `enabled` is
 * false. A read refused or thrown is logged and told.
 */
export function useReceivableAssets(enabled: boolean): ReceivableAsset[] {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();
  const [assets, setAssets] = useState<ReceivableAsset[]>([]);

  const load = useCallback(async () => {
    const fail = (error: unknown) => {
      logger.error("[useReceivableAssets] the assets were not read", { error });
      showSnackbar(t("share_exchange.error_assets_unread"), "error");
    };
    let res: Awaited<ReturnType<typeof accountDetailsGateway.getNonCashAssets>>;
    try {
      res = await accountDetailsGateway.getNonCashAssets();
    } catch (e) {
      fail(e);
      return;
    }
    if (res.status === "error") {
      fail(res.error);
      return;
    }
    setAssets(
      res.data.map((a) => ({
        id: a.id,
        name: a.name,
        reference: a.reference,
        currency: a.currency,
      })),
    );
  }, [t, showSnackbar]);

  useEffect(() => {
    if (!enabled) return;
    void load();
    const unlisten = accountDetailsGateway.subscribeToEvents((type) => {
      if (type === "AssetUpdated") void load();
    });
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, [enabled, load]);

  return assets;
}
