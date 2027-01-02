import { useCachedAssets } from "../gateway";

/** What the asset list says of a holding's asset; neither, for one it does not know. */
export function useAssetFlags(assetId: string) {
  const asset = useCachedAssets().find((a) => a.id === assetId);
  return {
    isArchived: asset?.is_archived ?? false,
    isPriceRefreshBlocked: asset?.price_refresh_blocked ?? false,
  };
}
