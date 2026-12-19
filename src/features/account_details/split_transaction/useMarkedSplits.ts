import { useCallback, useState } from "react";
import { logger } from "@/lib/logger";
import type { I18nMessage } from "@/ui/format/i18n";
import { splitGateway } from "./gateway";
import { splitMarkErrorToI18n } from "./presenter";

interface MarkedSplitsInput {
  accountId: string;
  assetId: string;
  /** Called once a mark is removed, and after a refusal: the list shown was behind. */
  onRestored: () => void;
}

/** MKT-236 — removes the mark of a split marked as handled, one at a time. */
export function useMarkedSplits({ accountId, assetId, onRestored }: MarkedSplitsInput) {
  const [restoringDate, setRestoringDate] = useState<string | null>(null);
  const [error, setError] = useState<I18nMessage | null>(null);

  const restore = useCallback(
    async (date: string) => {
      setRestoringDate(date);
      setError(null);
      try {
        const res = await splitGateway.removeSplitMark(accountId, assetId, date);
        if (res.status === "error") setError(splitMarkErrorToI18n(res.error));
      } catch (e) {
        logger.error("Failed to remove a split mark", { error: e, assetId });
        setError({ key: "error.Unknown" });
      } finally {
        setRestoringDate(null);
      }
      onRestored();
    },
    [accountId, assetId, onRestored],
  );

  return { restore, restoringDate, error };
}
