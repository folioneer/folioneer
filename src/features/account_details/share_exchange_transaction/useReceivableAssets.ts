import { useCallback, useEffect, useState } from "react";
import { logger } from "@/lib/logger";
import { accountDetailsGateway } from "../gateway";
import type { ReceivableAsset } from "./useShareExchange";

/**
 * The assets a share exchange can bring in, as the core lists them (every asset but the Cash
 * Assets); the core refuses the asset given up and an archived one (SHX-010, F32). Read again
 * when an asset is added, created from the form included. Nothing is read when `enabled` is
 * false.
 */
export function useReceivableAssets(enabled: boolean): ReceivableAsset[] {
  const [assets, setAssets] = useState<ReceivableAsset[]>([]);

  const load = useCallback(async () => {
    const res = await accountDetailsGateway.getNonCashAssets();
    if (res.status === "error") {
      logger.error("[useReceivableAssets] the assets were not read", { error: res.error });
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
  }, []);

  useEffect(() => {
    if (!enabled) return;
    void load();
    const unlisten = accountDetailsGateway.subscribeToEvents((type) => {
      if (type === "AssetUpdated" || type === "SyncCompleted") void load();
    });
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, [enabled, load]);

  return assets;
}
