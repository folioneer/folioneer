import { useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { HoldingDetail } from "@/bindings";
import { isArchivedAccount, otherAccounts } from "@/lib/accountChoices";
import { isCashAsset } from "@/lib/cashAsset";
import { isPositiveQuantity } from "@/lib/microUnits";
import { patchModalSearch, useOpenOnModalParam } from "@/lib/modalSearch";
import {
  getPerfPeriod,
  setPerfPeriod as persistPerfPeriod,
  type StoredPerfPeriod,
} from "@/lib/perfPeriodStorage";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import { useToday } from "@/lib/useToday";
import { formatIsoDateNumeric } from "@/ui/format/date";
import { useCachedAssets } from "../gateway";
import { toLotsTarget } from "../holding_lots/presenter";
import type { ShareExchangeTarget } from "../share_exchange_transaction/useShareExchange";
import { toPriceableAssets } from "../shared/presenter";
import type {
  CashTransferTarget,
  FractionTarget,
  HoldingLotsTarget,
  HoldingNoteTarget,
  ModalTarget,
  SellTarget,
  TransferTarget,
  WriteOffTarget,
} from "../shared/types";
import { useAccountDetails } from "./useAccountDetails";
import { usePriceActions } from "./usePriceActions";
import { useSplitActions } from "./useSplitActions";

/**
 * Orchestration hook for AccountDetailsView. Bundles the data hook
 * (`useAccountDetails`) with the modal-state machine (Buy / Sell / Price /
 * Price-history / Open-balance / Deposit / Withdrawal) so the view component
 * stays a thin renderer.
 *
 * Splitting state out of the .tsx avoids the temptation to test the view's
 * orchestration via DOM-level RTL setups; this hook can be unit-tested in
 * isolation.
 */
export function useAccountDetailsView(accountId: string) {
  const navigate = useNavigate();
  // As-of valuation date: none, or today (DEM-017), is the live view; another is read-only.
  const [asOfDate, setAsOfDate] = useState("");
  const today = useToday();
  const isAsOf = asOfDate !== "" && asOfDate !== today;
  // DEM-020 — the demo reads as the as-of view does: no action that would record.
  const demoOpen = useAppStore(selectDemoOpen);
  const accounts = useAppStore((state) => state.accounts);
  // ACC-061 — nothing is recorded in an archived account, nor at a past date.
  const archived = isArchivedAccount(accounts, accountId);
  const isClosedToRecording = isAsOf || archived;
  const readOnly = isClosedToRecording || demoOpen;
  const data = useAccountDetails(accountId, isAsOf ? asOfDate : "");
  const cachedAssets = useCachedAssets();
  const { i18n } = useTranslation();
  const accountCurrency = accounts.find((a) => a.id === accountId)?.currency ?? "";
  // FEE-076 — gate for every % management-fee surface on this view.
  const managementFeesEnabled =
    accounts.find((a) => a.id === accountId)?.management_fees_enabled ?? false;

  // ACD-054 — performance-column period, remembered per account. The windowed
  // returns are a live-view metric, so the as-of view pins the column to the
  // since-start figure and the setter is inert while a past date is selected.
  const [perfPeriodState, setPerfPeriodState] = useState<StoredPerfPeriod>(
    () => getPerfPeriod(accountId) ?? "since_start",
  );

  // Restore the remembered period when switching to another account without a remount.
  useEffect(() => {
    setPerfPeriodState(getPerfPeriod(accountId) ?? "since_start");
  }, [accountId]);

  const setPerfPeriod = useCallback(
    (period: StoredPerfPeriod) => {
      if (isAsOf) return;
      setPerfPeriodState(period);
      persistPerfPeriod(accountId, period);
    },
    [accountId, isAsOf],
  );

  // ---------------------------------------------------------------------------
  // Modal targets / open flags
  // ---------------------------------------------------------------------------
  const [buyTarget, setBuyTarget] = useState<ModalTarget | null>(null);
  const [sellTarget, setSellTarget] = useState<SellTarget | null>(null);
  const [historyTarget, setHistoryTarget] = useState<HoldingDetail | null>(null);
  const [openBalanceOpen, setOpenBalanceOpen] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const [depositOpen, setDepositOpen] = useState(false);
  const [withdrawalOpen, setWithdrawalOpen] = useState(false);
  const [dividendOpen, setDividendOpen] = useState(false);
  const [freeSharesOpen, setFreeSharesOpen] = useState(false);
  const [managementFeeOpen, setManagementFeeOpen] = useState(false);
  const [interestOpen, setInterestOpen] = useState(false);
  const [feeScheduleTarget, setFeeScheduleTarget] = useState<{
    assetId: string;
    assetName: string;
  } | null>(null);
  const [fractionTarget, setFractionTarget] = useState<FractionTarget | null>(null);
  const [writeOffTarget, setWriteOffTarget] = useState<WriteOffTarget | null>(null);
  const [transferTarget, setTransferTarget] = useState<TransferTarget | null>(null);
  const [cashTransferTarget, setCashTransferTarget] = useState<CashTransferTarget | null>(null);
  const [shareExchangeTarget, setShareExchangeTarget] = useState<ShareExchangeTarget | null>(null);
  const [holdingNoteTarget, setHoldingNoteTarget] = useState<HoldingNoteTarget | null>(null);
  const [lotsTarget, setLotsTarget] = useState<HoldingLotsTarget | null>(null);

  // ---------------------------------------------------------------------------
  // Handlers
  // ---------------------------------------------------------------------------
  // ACD-035/036 — open the Add Transaction modal in place via the shell-mounted
  // AddTransactionModalMount (URL-driven), rather than navigating to a page. No
  // cross-feature import: the FAB only mutates URL params. No-op in as-of (read-only).
  const handleAddTransaction = useCallback(() => {
    if (isClosedToRecording) return;
    patchModalSearch(navigate, { modal: "add-transaction", prefillAccountId: accountId });
  }, [navigate, accountId, isClosedToRecording]);

  const handleBuyOpen = useCallback(
    (target: ModalTarget) => {
      if (isClosedToRecording) return;
      setBuyTarget(target);
    },
    [isClosedToRecording],
  );
  const handleBuyClose = useCallback(() => setBuyTarget(null), []);
  const handleBuySuccess = useCallback(() => {
    setBuyTarget(null);
    data.retry();
  }, [data]);

  const handleSellOpen = useCallback(
    (target: SellTarget) => {
      if (isClosedToRecording) return;
      setSellTarget(target);
    },
    [isClosedToRecording],
  );
  const handleSellClose = useCallback(() => setSellTarget(null), []);
  const handleSellSuccess = useCallback(() => {
    setSellTarget(null);
    data.retry();
  }, [data]);

  // MKT-072 — open price history modal for a holding
  const handlePriceHistory = useCallback(
    (assetId: string) => {
      const holding = data.holdingDetails.find((h) => h.asset_id === assetId);
      if (holding) setHistoryTarget(holding);
    },
    [data.holdingDetails],
  );
  const handleHistoryClose = useCallback(() => setHistoryTarget(null), []);

  const handleOpenBalanceOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setOpenBalanceOpen(true);
  }, [isClosedToRecording]);
  const handleOpenBalanceClose = useCallback(() => setOpenBalanceOpen(false), []);
  const handleOpenBalanceSuccess = useCallback(() => {
    setOpenBalanceOpen(false);
    data.retry();
  }, [data]);

  const handleImportOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setImportOpen(true);
  }, [isClosedToRecording]);
  const handleImportClose = useCallback(() => setImportOpen(false), []);
  // #1030 — the first steps' "Enter today's positions" and "Import a file".
  useOpenOnModalParam("opening-balance", handleOpenBalanceOpen);
  useOpenOnModalParam("account-import", handleImportOpen);

  const handleDepositOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setDepositOpen(true);
  }, [isClosedToRecording]);
  const handleDepositClose = useCallback(() => setDepositOpen(false), []);
  const handleDepositSuccess = useCallback(() => {
    setDepositOpen(false);
    data.retry();
  }, [data]);

  const handleWithdrawalOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setWithdrawalOpen(true);
  }, [isClosedToRecording]);
  const handleWithdrawalClose = useCallback(() => setWithdrawalOpen(false), []);
  const handleWithdrawalSuccess = useCallback(() => {
    setWithdrawalOpen(false);
    data.retry();
  }, [data]);

  // #864's mock — dividend modal state (entered from the header)
  const handleDividendOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setDividendOpen(true);
  }, [isClosedToRecording]);
  const handleDividendClose = useCallback(() => setDividendOpen(false), []);
  const handleDividendSuccess = useCallback(() => {
    setDividendOpen(false);
    data.retry();
  }, [data]);
  // #734's mock — "add another" refreshes the data but keeps the modal open.
  const handleDividendRecorded = useCallback(() => {
    data.retry();
  }, [data]);

  // #864's mock — free-shares modal state (entered from the header).
  const handleFreeSharesOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setFreeSharesOpen(true);
  }, [isClosedToRecording]);
  const handleFreeSharesClose = useCallback(() => setFreeSharesOpen(false), []);
  const handleFreeSharesSuccess = useCallback(() => {
    setFreeSharesOpen(false);
    data.retry();
  }, [data]);

  // #864's mock — one-off management-fee modal state (entered from the header).
  const handleManagementFeeOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setManagementFeeOpen(true);
  }, [isClosedToRecording]);
  const handleManagementFeeClose = useCallback(() => setManagementFeeOpen(false), []);
  const handleManagementFeeSuccess = useCallback(() => {
    setManagementFeeOpen(false);
    data.retry();
  }, [data]);

  // #864's mock — interest modal state (entered from the header).
  const handleInterestOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setInterestOpen(true);
  }, [isClosedToRecording]);
  const handleInterestClose = useCallback(() => setInterestOpen(false), []);
  const handleInterestSuccess = useCallback(() => {
    setInterestOpen(false);
    data.retry();
  }, [data]);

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
    data.retry();
  }, [data]);

  const split = useSplitActions({
    accountId,
    isAsOf: isClosedToRecording,
    holdingDetails: data.holdingDetails,
    retry: data.retry,
  });

  // FRA-010 — the form of a fraction sold for cash, opened per holding from its row action.
  const handleFractionOpen = useCallback(
    (assetId: string) => {
      if (isClosedToRecording) return;
      const holding = data.holdingDetails.find((h) => h.asset_id === assetId);
      if (!holding) return;
      setFractionTarget({ assetId: holding.asset_id, assetName: holding.asset_name });
    },
    [isClosedToRecording, data.holdingDetails],
  );
  const handleFractionClose = useCallback(() => setFractionTarget(null), []);
  const handleFractionSuccess = useCallback(() => {
    setFractionTarget(null);
    data.retry();
  }, [data]);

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
    data.retry();
  }, [data]);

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
    data.retry();
  }, [data]);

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
    data.retry();
  }, [data]);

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
    data.retry();
  }, [data]);

  // HNO-042 — note modal, opened per holding from its row action. The holding
  // detail supplies the stored note (text + alarm) the modal prefills from
  // (HNO-020); no note yet → create mode.
  const handleHoldingNoteOpen = useCallback(
    (assetId: string) => {
      if (isClosedToRecording) return;
      const holding = data.holdingDetails.find((h) => h.asset_id === assetId);
      if (!holding) return;
      setHoldingNoteTarget({
        assetId: holding.asset_id,
        assetName: holding.asset_name,
        assetCurrency: holding.asset_currency,
        existing:
          holding.note_text !== null
            ? {
                text: holding.note_text,
                thresholdPrice: holding.note_threshold_price,
                thresholdDirection: holding.note_threshold_direction,
              }
            : null,
      });
    },
    [isClosedToRecording, data.holdingDetails],
  );
  const handleHoldingNoteClose = useCallback(() => setHoldingNoteTarget(null), []);

  // #515 (the validated mock), CBM-034 — the lots of a holding, on an account under FIFO
  // (under the weighted average there are none).
  const showsLots =
    !isAsOf && accounts.find((a) => a.id === accountId)?.cost_basis_method === "Fifo";
  const handleLotsOpen = useCallback(
    (assetId: string) => {
      const holding = data.holdingDetails.find((h) => h.asset_id === assetId);
      if (!holding) return;
      setLotsTarget(toLotsTarget(holding, accountCurrency));
    },
    [data.holdingDetails, accountCurrency],
  );
  const handleLotsClose = useCallback(() => setLotsTarget(null), []);
  // HNO-022 — the success path re-fetches the read so the row's note + bell update.
  const handleHoldingNoteSuccess = useCallback(() => {
    setHoldingNoteTarget(null);
    data.retry();
  }, [data]);

  const priceActions = usePriceActions({ accountId, isAsOf: isClosedToRecording });

  // ---------------------------------------------------------------------------
  // Derived flags
  // ---------------------------------------------------------------------------
  // CSH-098 — the asset-positions empty state excludes the always-present Cash row.
  const hasNonCashActiveHoldings = data.holdings.some((row) => !row.isCash);
  const hasClosedHoldings = data.summary?.hasClosedHoldings ?? false;
  // Active, non-cash holdings (quantity > 0) — the candidate assets for the
  // dividend, free-shares, and management-fee modals (DIV-011, #734's mock, FSD-011, FEE-011/012).
  // Memoized so the stable reference does not invalidate each modal's `assetOptions`
  // memo on every parent render.
  const activeNonCashHoldings = useMemo(
    () =>
      data.holdingDetails
        .filter((h) => !isCashAsset(h.asset_id) && isPositiveQuantity(h.quantity))
        .map((h) => ({
          assetId: h.asset_id,
          assetName: h.asset_name,
          assetCurrency: h.asset_currency,
        })),
    [data.holdingDetails],
  );
  // #734's mock / DIV-011 — the dividend modal's candidates: the open positions, then the closed
  // ones, since a dividend counts what was held on its date. A closed position's currency
  // comes from the cached asset catalog; one the catalog does not know is left out.
  const dividendPayingAssets = useMemo(() => {
    const currencyByAssetId = new Map(cachedAssets.map((asset) => [asset.id, asset.currency]));
    const closed = data.closedHoldings.flatMap((h) => {
      const assetCurrency = currencyByAssetId.get(h.assetId);
      return assetCurrency ? [{ assetId: h.assetId, assetName: h.assetName, assetCurrency }] : [];
    });
    return [...activeNonCashHoldings, ...closed];
  }, [activeNonCashHoldings, data.closedHoldings, cachedAssets]);
  // INT-020/023 — candidate assets for the interest modal: the account's cash
  // line (always a valid interest target, even at a zero balance) plus the
  // active non-cash holdings whose asset carries the `interest_bearing` flag
  // (AST-024). The holding detail does not carry the flag, so it is resolved
  // from the cached asset catalog. Memoized for the same stable-reference
  // reason as above.
  const interestEligibleHoldings = useMemo(() => {
    const interestBearingByAssetId = new Map(
      cachedAssets.map((asset) => [asset.id, asset.interest_bearing]),
    );
    return data.holdingDetails
      .filter(
        (h) =>
          isCashAsset(h.asset_id) ||
          (isPositiveQuantity(h.quantity) && interestBearingByAssetId.get(h.asset_id) === true),
      )
      .map((h) => ({
        assetId: h.asset_id,
        assetName: h.asset_name,
        assetCurrency: h.asset_currency,
      }));
  }, [data.holdingDetails, cachedAssets]);
  // MKT-011 — priceable holdings for the price modal's asset combobox. Memoized
  // so the stable reference does not thrash the combobox on every parent render
  // (e.g. an AssetPriceUpdated event while the modal is open).
  const priceableAssets = useMemo(() => toPriceableAssets(data.holdings), [data.holdings]);
  return {
    // Data layer (re-exposed)
    isLoading: data.isLoading,
    error: data.error,
    retry: data.reload,
    summary: data.summary,
    holdings: data.holdings,
    holdingDetails: data.holdingDetails,
    closedHoldings: data.closedHoldings,
    // As-of (read-only past-date valuation)
    asOfDate,
    // As-of date formatted in the user's locale, for the read-only banner (F5).
    asOfDateFormatted: formatIsoDateNumeric(asOfDate, i18n.language),
    // Date shown in the selector: the chosen past date, or "" in the live view so
    // the field renders its "Today" placeholder instead of the literal current date.
    asOfDisplayDate: isAsOf ? asOfDate : "",
    setAsOfDate,
    isAsOf,
    readOnly,
    archived,
    // ACD-054 — selected performance-column period; since-start in the as-of view.
    perfPeriod: isAsOf ? ("since_start" as const) : perfPeriodState,
    setPerfPeriod,
    // Derived
    accountCurrency,
    managementFeesEnabled,
    hasNonCashActiveHoldings,
    hasClosedHoldings,
    activeNonCashHoldings,
    dividendPayingAssets,
    interestEligibleHoldings,
    priceableAssets,
    // Modal targets / flags
    buyTarget,
    sellTarget,
    historyTarget,
    openBalanceOpen,
    importOpen,
    depositOpen,
    withdrawalOpen,
    dividendOpen,
    freeSharesOpen,
    managementFeeOpen,
    interestOpen,
    feeScheduleTarget,
    fractionTarget,
    writeOffTarget,
    transferTarget,
    transferDestinations,
    cashTransferTarget,
    shareExchangeTarget,
    holdingNoteTarget,
    lotsTarget,
    showsLots,
    // Handlers
    handleAddTransaction,
    handleBuyOpen,
    handleBuyClose,
    handleBuySuccess,
    handleSellOpen,
    handleSellClose,
    handleSellSuccess,
    handlePriceHistory,
    handleHistoryClose,
    handleOpenBalanceOpen,
    handleImportOpen,
    handleImportClose,
    handleOpenBalanceClose,
    handleOpenBalanceSuccess,
    handleDepositOpen,
    handleDepositClose,
    handleDepositSuccess,
    handleWithdrawalOpen,
    handleWithdrawalClose,
    handleWithdrawalSuccess,
    handleDividendOpen,
    handleDividendClose,
    handleDividendSuccess,
    handleDividendRecorded,
    handleFreeSharesOpen,
    handleFreeSharesClose,
    handleFreeSharesSuccess,
    handleManagementFeeOpen,
    handleManagementFeeClose,
    handleManagementFeeSuccess,
    handleInterestOpen,
    handleInterestClose,
    handleInterestSuccess,
    handleFeeScheduleOpen,
    handleFeeScheduleClose,
    handleFeeScheduleSuccess,
    ...split,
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
    handleHoldingNoteOpen,
    handleHoldingNoteClose,
    handleLotsOpen,
    handleLotsClose,
    handleHoldingNoteSuccess,
    ...priceActions,
  };
}
