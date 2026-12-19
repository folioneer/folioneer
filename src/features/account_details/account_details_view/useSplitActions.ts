import { useCallback, useState } from "react";
import type { HoldingDetail } from "@/bindings";
import type { SplitTarget } from "../shared/types";

interface SplitActionsInput {
  /** A past date is read-only: no form opens. */
  isAsOf: boolean;
  holdingDetails: HoldingDetail[];
  /** Reads the account's details again. */
  retry: () => void;
}

/** The split actions of the account details view: the split form's target and its handlers. */
export function useSplitActions({ isAsOf, holdingDetails, retry }: SplitActionsInput) {
  const [splitTarget, setSplitTarget] = useState<SplitTarget | null>(null);

  // SPL-061 — split modal, opened per holding from its row action; MKT-233 — or from an
  // unrecorded split, filled with its date and ratio.
  const handleSplitOpen = useCallback(
    (assetId: string, prefill?: SplitTarget["prefill"]) => {
      if (isAsOf) return;
      const holding = holdingDetails.find((h) => h.asset_id === assetId);
      if (!holding) return;
      setSplitTarget({
        assetId: holding.asset_id,
        assetName: holding.asset_name,
        prefill,
      });
    },
    [isAsOf, holdingDetails],
  );
  const handleSplitClose = useCallback(() => setSplitTarget(null), []);
  const handleSplitSuccess = useCallback(() => {
    setSplitTarget(null);
    retry();
  }, [retry]);

  return { splitTarget, handleSplitOpen, handleSplitClose, handleSplitSuccess };
}
