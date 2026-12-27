import { useCallback, useEffect, useRef, useState } from "react";
import type { AssetPrice } from "@/bindings";
import { logger } from "@/lib/logger";
import type { I18nMessage } from "@/ui/format/i18n";
import { accountDetailsGateway } from "../gateway";
import { assetPriceMutationErrorToI18n } from "../shared/priceMessages";

const UNKNOWN_ERROR: I18nMessage = { key: "error.Unknown" };

interface UsePriceHistoryProps {
  assetId: string;
}

export interface UsePriceHistoryResult {
  prices: AssetPrice[];
  isLoading: boolean;
  fetchError: I18nMessage | null;
  deleteError: I18nMessage | null;
  deletingDate: string | null;
  refetch: () => void;
  /** Re-fetches behind the loading state (the Retry button after an error, F29). */
  reload: () => void;
  /** Returns true on success, false on failure. */
  confirmDelete: (date: string) => Promise<boolean>;
}

export function usePriceHistory({ assetId }: UsePriceHistoryProps): UsePriceHistoryResult {
  const [prices, setPrices] = useState<AssetPrice[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [fetchError, setFetchError] = useState<I18nMessage | null>(null);
  const [deleteError, setDeleteError] = useState<I18nMessage | null>(null);
  const [deletingDate, setDeletingDate] = useState<string | null>(null);

  // F29 — only the answer to the latest request is shown; an earlier one arriving late is dropped.
  const latestRequest = useRef(0);

  const loadPrices = useCallback(async () => {
    const request = ++latestRequest.current;
    try {
      const result = await accountDetailsGateway.getAssetPrices(assetId);
      if (request !== latestRequest.current) return;
      if (result.status === "ok") {
        setPrices(result.data);
        setFetchError(null);
      } else {
        logger.error("[usePriceHistory] getAssetPrices failed", result.error);
        setFetchError(assetPriceMutationErrorToI18n(result.error));
      }
    } catch (err) {
      if (request !== latestRequest.current) return;
      logger.error("[usePriceHistory] getAssetPrices threw", err);
      setFetchError(UNKNOWN_ERROR);
    } finally {
      if (request === latestRequest.current) setIsLoading(false);
    }
  }, [assetId]);

  useEffect(() => {
    // F29 — the loading state shows for the first load and a change of key only;
    // a re-fetch after a change keeps the current rows on screen.
    setIsLoading(true);
    loadPrices();
  }, [loadPrices]);

  const confirmDelete = useCallback(
    async (date: string): Promise<boolean> => {
      setDeletingDate(date);
      try {
        const result = await accountDetailsGateway.deleteAssetPrice(assetId, date);
        if (result.status === "ok") {
          setDeleteError(null);
          loadPrices();
          return true;
        }
        logger.error("[usePriceHistory] deleteAssetPrice failed", result.error);
        setDeleteError(assetPriceMutationErrorToI18n(result.error));
      } catch (err) {
        logger.error("[usePriceHistory] deleteAssetPrice threw", { error: err });
        setDeleteError(UNKNOWN_ERROR);
      } finally {
        setDeletingDate(null);
      }
      return false;
    },
    [assetId, loadPrices],
  );

  // F29 — a retry the user asks for shows the loading state; a re-fetch after a change does not.
  const reload = useCallback(() => {
    setIsLoading(true);
    return loadPrices();
  }, [loadPrices]);

  return {
    prices,
    isLoading,
    fetchError,
    deleteError,
    deletingDate,
    refetch: loadPrices,
    reload,
    confirmDelete,
  };
}
