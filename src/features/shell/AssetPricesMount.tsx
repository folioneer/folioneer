import { useNavigate, useSearch } from "@tanstack/react-router";
import { useCallback, useEffect } from "react";
import { PriceHistoryModal } from "@/features/account_details/price_history/PriceHistoryModal";
import { useTogglePriceSource } from "@/features/account_details/price_history/useTogglePriceSource";
import { logger } from "@/lib/logger";
import { patchModalSearch } from "@/lib/modalSearch";
import { selectHasExternalProvider, useAppStore } from "@/lib/store";

/** Shell-level mount of an asset's prices (MKT-070): `modal=asset-prices&pricesAssetId=…`. */
export function AssetPricesMount() {
  const search = useSearch({ strict: false }) as Record<string, unknown>;
  const navigate = useNavigate();
  const assetId = search.modal === "asset-prices" ? search.pricesAssetId : undefined;
  const asset = useAppStore((state) => state.assets.find((a) => a.id === assetId));
  // MKT-212 — the choice is offered only when something can be fetched.
  const hasExternalProvider = useAppStore(selectHasExternalProvider);
  const togglePriceSource = useTogglePriceSource();

  useEffect(() => {
    logger.info("[AssetPricesMount] mounted");
  }, []);

  const close = useCallback(() => {
    const closed = { modal: undefined, pricesAssetId: undefined };
    patchModalSearch(navigate, closed, { replace: true });
  }, [navigate]);

  if (!asset) return null;

  const priced = {
    assetId: asset.id,
    assetName: asset.name,
    assetCurrency: asset.currency,
    isArchived: asset.is_archived,
  };
  return (
    <PriceHistoryModal
      isOpen
      onClose={close}
      asset={priced}
      accountId={null}
      priceableAssets={[priced]}
      onTogglePriceRefreshBlocked={hasExternalProvider ? togglePriceSource : undefined}
    />
  );
}
