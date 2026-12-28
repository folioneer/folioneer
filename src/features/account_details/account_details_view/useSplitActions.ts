import { useCallback, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { HoldingDetail } from "@/bindings";
import { logger } from "@/lib/logger";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { SplitTarget } from "../shared/types";
import { splitGateway } from "../split_transaction/gateway";
import { splitMarkErrorToI18n } from "../split_transaction/presenter";

interface SplitActionsInput {
  accountId: string;
  /** An archived account: no form opens and nothing is marked. */
  isClosedToRecording: boolean;
  holdingDetails: HoldingDetail[];
  /** Reads the account's details again. */
  retry: () => void;
}

/**
 * The split actions of the account details view: the split form's target and its handlers,
 * and the mark that says an unrecorded split is handled (MKT-235).
 */
export function useSplitActions({
  accountId,
  isClosedToRecording,
  holdingDetails,
  retry,
}: SplitActionsInput) {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();
  const [opened, setOpened] = useState<SplitTarget | null>(null);

  // SPL-061 — split modal, opened per holding from its row action; MKT-233 — or from an
  // unrecorded split, filled with its date and ratio.
  const handleSplitOpen = useCallback(
    (assetId: string, prefill?: SplitTarget["prefill"]) => {
      if (isClosedToRecording) return;
      const holding = holdingDetails.find((h) => h.asset_id === assetId);
      if (!holding) return;
      setOpened({
        assetId: holding.asset_id,
        assetName: holding.asset_name,
        prefill,
      });
    },
    [isClosedToRecording, holdingDetails],
  );
  const handleSplitClose = useCallback(() => setOpened(null), []);
  const handleSplitSuccess = useCallback(() => {
    setOpened(null);
    retry();
  }, [retry]);

  // MKT-236 — the open form lists the holding's marked splits as the account reads them now:
  // one restored leaves the list as soon as the details are read again.
  const splitTarget = useMemo<SplitTarget | null>(() => {
    if (!opened) return null;
    const holding = holdingDetails.find((h) => h.asset_id === opened.assetId);
    return { ...opened, markedSplits: holding?.marked_splits ?? [] };
  }, [opened, holdingDetails]);

  // MKT-235 — mark an unrecorded split as handled in this account. Refused or not, the
  // details are read again: a refusal says the row was behind (MKT-237). A second click on
  // the same split while the first is answered is ignored: it would be refused as marked.
  const marking = useRef(new Set<string>());
  const handleSplitMark = useCallback(
    async (assetId: string, date: string) => {
      const key = `${assetId} ${date}`;
      if (isClosedToRecording || marking.current.has(key)) return;
      marking.current.add(key);
      try {
        const res = await splitGateway.addSplitMark(accountId, assetId, date);
        if (res.status === "error") {
          showSnackbar(t(splitMarkErrorToI18n(res.error).key), "error");
        }
      } catch (e) {
        logger.error("Failed to mark a split as handled", { error: e, assetId });
        showSnackbar(t("error.Unknown"), "error");
      } finally {
        marking.current.delete(key);
      }
      retry();
    },
    [accountId, isClosedToRecording, retry, showSnackbar, t],
  );

  return {
    splitTarget,
    handleSplitOpen,
    handleSplitClose,
    handleSplitSuccess,
    handleSplitMark,
    handleSplitMarkRestored: retry,
  };
}
