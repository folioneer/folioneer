import { useEffect, useState } from "react";
import type { AssetKind, AssetLookupResult } from "@/bindings";
import { AddAssetModal } from "@/features/assets/add_asset/AddAsset";
import { WebLookupModal } from "@/features/assets/web_lookup";
import { useAssetCreationRequest } from "@/lib/assetCreationRequest";
import { logger } from "@/lib/logger";

/** Shell-level mount of the asset creation, for a feature that asks for it (IMP-052, WEB-010A). */
export function AssetCreationMount() {
  const request = useAssetCreationRequest((state) => state.request);
  const close = useAssetCreationRequest((state) => state.close);

  useEffect(() => {
    logger.info("[AssetCreationMount] mounted");
  }, []);

  if (!request) return null;

  if ("keyword" in request) {
    return (
      <WebLookupModal
        isOpen
        initialKeyword={request.keyword}
        onSuccess={request.onCreated}
        onClose={close}
      />
    );
  }
  return (
    <AssetCreationForm prefill={request.prefill} onCreated={request.onCreated} onClose={close} />
  );
}

/** One request's form: a Listed asset needs an ISIN, so a request without one starts Custom. */
function AssetCreationForm({
  prefill,
  onCreated,
  onClose,
}: {
  prefill: AssetLookupResult;
  onCreated: (assetId: string) => void;
  onClose: () => void;
}) {
  const [kind, setKind] = useState<AssetKind>(prefill.isin ? "Listed" : "Custom");
  return (
    <AddAssetModal
      isOpen
      onClose={onClose}
      kind={kind}
      onKindChange={setKind}
      prefill={prefill}
      onSuccess={onCreated}
    />
  );
}
