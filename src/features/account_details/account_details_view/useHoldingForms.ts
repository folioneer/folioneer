import { useCallback, useMemo, useState } from "react";
import type { HoldingDetail } from "@/bindings";
import { otherAccounts } from "@/lib/accountChoices";
import { useAppStore } from "@/lib/store";
import { useCachedAssets } from "../gateway";
import { toLotsTarget } from "../holding_lots/presenter";
import type { ShareExchangeTarget } from "../share_exchange_transaction/useShareExchange";
import type {
  CashTransferTarget,
  FractionTarget,
  HoldingLotsTarget,
  TransferTarget,
  WriteOffTarget,
} from "../shared/types";
import { useSplitActions } from "./useSplitActions";

interface HoldingFormsInput {
  accountId: string;
  /** An archived account: no form that records opens. */
  isClosedToRecording: boolean;
  /** Reads the account's details again. */
  retry: () => void;
  holdingDetails: HoldingDetail[];
}

/** The forms the actions of a holding's row open, and the cash row's transfer. */
export function useHoldingForms({
  accountId,
  isClosedToRecording,
  retry,
  holdingDetails,
}: HoldingFormsInput) {
  const accounts = useAppStore((state) => state.accounts);
  const cachedAssets = useCachedAssets();
  const [feeScheduleTarget, setFeeScheduleTarget] = useState<{
    assetId: string;
    assetName: string;
  } | null>(null);
  const [fractionTarget, setFractionTarget] = useState<FractionTarget | null>(null);
  const [writeOffTarget, setWriteOffTarget] = useState<WriteOffTarget | null>(null);
  const [transferTarget, setTransferTarget] = useState<TransferTarget | null>(null);
  const [cashTransferTarget, setCashTransferTarget] = useState<CashTransferTarget | null>(null);
  const [shareExchangeTarget, setShareExchangeTarget] = useState<ShareExchangeTarget | null>(null);
  const [lotsTarget, setLotsTarget] = useState<HoldingLotsTarget | null>(null);

  // FEE-011 — recurring fee-schedule modal, opened per holding from its row action.
  const handleFeeScheduleOpen = useCallback(
    (assetId: string, assetName: string) => {
      if (isClosedToRecording) return;
      setFeeScheduleTarget({ assetId, assetName });
    },
    [isClosedToRecording],
  );
  const handleFeeScheduleClose = useCallback(() => setFeeScheduleTarget(null), []);
  const handleFeeScheduleSuccess = useCallback(() => {
    setFeeScheduleTarget(null);
    retry();
  }, [retry]);

  const split = useSplitActions({
    accountId,
    isClosedToRecording,
    holdingDetails,
    retry,
  });

  // FRA-010 — the form of a fraction sold for cash, opened per holding from its row action.
  const handleFractionOpen = useCallback(
    (assetId: string) => {
      if (isClosedToRecording) return;
      const holding = holdingDetails.find((h) => h.asset_id === assetId);
      if (!holding) return;
      setFractionTarget({ assetId: holding.asset_id, assetName: holding.asset_name });
    },
    [isClosedToRecording, holdingDetails],
  );
  const handleFractionClose = useCallback(() => setFractionTarget(null), []);
  const handleFractionSuccess = useCallback(() => {
    setFractionTarget(null);
    retry();
  }, [retry]);

  // WOF-050 — write-off form, opened per holding from its row action.
  const handleWriteOffOpen = useCallback(
    (target: WriteOffTarget) => {
      if (isClosedToRecording) return;
      setWriteOffTarget(target);
    },
    [isClosedToRecording],
  );
  const handleWriteOffClose = useCallback(() => setWriteOffTarget(null), []);
  const handleWriteOffSuccess = useCallback(() => {
    setWriteOffTarget(null);
    retry();
  }, [retry]);

  // TRF-050 — transfer form, opened per holding from its row action, to the portfolio's
  // other accounts (TRF-051).
  const transferDestinations = useMemo(
    () => otherAccounts(accounts, accountId),
    [accounts, accountId],
  );
  const handleTransferOpen = useCallback(
    (target: TransferTarget) => {
      if (isClosedToRecording) return;
      setTransferTarget(target);
    },
    [isClosedToRecording],
  );
  const handleTransferClose = useCallback(() => setTransferTarget(null), []);
  const handleTransferSuccess = useCallback(() => {
    setTransferTarget(null);
    retry();
  }, [retry]);

  // #619 (window.md § cash-transfer-form) — the cash transfer form, opened from the Cash row.
  const handleCashTransferOpen = useCallback(
    (target: CashTransferTarget) => {
      if (isClosedToRecording) return;
      setCashTransferTarget(target);
    },
    [isClosedToRecording],
  );
  const handleCashTransferClose = useCallback(() => setCashTransferTarget(null), []);
  const handleCashTransferSuccess = useCallback(() => {
    setCashTransferTarget(null);
    retry();
  }, [retry]);

  // #521 (window.md § share-exchange-form) — the share exchange form, opened per holding from
  // its row action.
  const handleShareExchangeOpen = useCallback(
    (target: TransferTarget) => {
      if (isClosedToRecording) return;
      const asset = cachedAssets.find((a) => a.id === target.assetId);
      setShareExchangeTarget({
        ...target,
        assetCurrency: asset?.currency ?? target.accountCurrency,
      });
    },
    [isClosedToRecording, cachedAssets],
  );
  const handleShareExchangeClose = useCallback(() => setShareExchangeTarget(null), []);
  const handleShareExchangeSuccess = useCallback(() => {
    setShareExchangeTarget(null);
    retry();
  }, [retry]);

  // #515 (the validated mock), CBM-034 — the lots of a holding, on an account under FIFO
  // (under the weighted average there are none).
  const account = accounts.find((a) => a.id === accountId);
  const accountCurrency = account?.currency ?? "";
  const showsLots = account?.cost_basis_method === "Fifo";
  const handleLotsOpen = useCallback(
    (assetId: string) => {
      const holding = holdingDetails.find((h) => h.asset_id === assetId);
      if (!holding) return;
      setLotsTarget(toLotsTarget(holding, accountCurrency));
    },
    [holdingDetails, accountCurrency],
  );
  const handleLotsClose = useCallback(() => setLotsTarget(null), []);
  return {
    feeScheduleTarget,
    fractionTarget,
    writeOffTarget,
    transferTarget,
    transferDestinations,
    cashTransferTarget,
    shareExchangeTarget,
    lotsTarget,
    showsLots,
    ...split,
    handleFeeScheduleOpen,
    handleFeeScheduleClose,
    handleFeeScheduleSuccess,
    handleFractionOpen,
    handleFractionClose,
    handleFractionSuccess,
    handleWriteOffOpen,
    handleWriteOffClose,
    handleWriteOffSuccess,
    handleTransferOpen,
    handleTransferClose,
    handleTransferSuccess,
    handleCashTransferOpen,
    handleCashTransferClose,
    handleCashTransferSuccess,
    handleShareExchangeOpen,
    handleShareExchangeClose,
    handleShareExchangeSuccess,
    handleLotsOpen,
    handleLotsClose,
  };
}
