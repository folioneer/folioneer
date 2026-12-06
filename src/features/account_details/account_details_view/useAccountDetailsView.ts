import { useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { HoldingDetail } from "@/bindings";
import { isCashAsset } from "@/lib/cashAsset";
import { logger } from "@/lib/logger";
import { isPositiveQuantity } from "@/lib/microUnits";
import { patchModalSearch, useOpenOnModalParam } from "@/lib/modalSearch";
import {
  getPerfPeriod,
  setPerfPeriod as persistPerfPeriod,
  type StoredPerfPeriod,
} from "@/lib/perfPeriodStorage";
import { otherAccounts, selectDemoOpen, useAppStore } from "@/lib/store";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { formatIsoDateNumeric, todayIso } from "@/ui/format/date";
import { accountDetailsGateway, useCachedAssets } from "../gateway";
import { toLotsTarget } from "../holding_lots/presenter";
import type { ShareExchangeTarget } from "../share_exchange_transaction/useShareExchange";
import {
  priceHistoryBackfillErrorToI18n,
  priceHistoryBackfillOutcomeToMessage,
  priceRefreshBlockedErrorToI18n,
  toPriceableAssets,
} from "../shared/presenter";
import type {
  CashTransferTarget,
  FractionTarget,
  HoldingLotsTarget,
  HoldingNoteTarget,
  ModalTarget,
  SellTarget,
  SplitTarget,
  TransferTarget,
  WriteOffTarget,
} from "../shared/types";
import { useAccountDetails } from "./useAccountDetails";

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
  // As-of valuation date: "" = live view (today); a non-empty ISO date loads a
  // read-only reconstruction. `isAsOf` is true only for a non-today date — picking
  // today (or clearing) keeps the live, mutable view.
  const [asOfDate, setAsOfDate] = useState("");
  const isAsOf = asOfDate !== "" && asOfDate !== todayIso();
  // DEM-020 — the demo reads as the as-of view does: no action that would record.
  const demoOpen = useAppStore(selectDemoOpen);
  const readOnly = isAsOf || demoOpen;
  const data = useAccountDetails(accountId, isAsOf ? asOfDate : "");
  const accounts = useAppStore((state) => state.accounts);
  const cachedAssets = useCachedAssets();
  const fetchAssets = useAppStore((state) => state.fetchAssets);
  const showSnackbar = useSnackbar();
  const { t, i18n } = useTranslation();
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
  const [splitTarget, setSplitTarget] = useState<SplitTarget | null>(null);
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
    if (isAsOf) return;
    patchModalSearch(navigate, { modal: "add-transaction", prefillAccountId: accountId });
  }, [navigate, accountId, isAsOf]);

  const handleBuyOpen = useCallback(
    (target: ModalTarget) => {
      if (isAsOf) return;
      setBuyTarget(target);
    },
    [isAsOf],
  );
  const handleBuyClose = useCallback(() => setBuyTarget(null), []);
  const handleBuySuccess = useCallback(() => {
    setBuyTarget(null);
    data.retry();
  }, [data]);

  const handleSellOpen = useCallback(
    (target: SellTarget) => {
      if (isAsOf) return;
      setSellTarget(target);
    },
    [isAsOf],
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
    if (isAsOf) return;
    setOpenBalanceOpen(true);
  }, [isAsOf]);
  const handleOpenBalanceClose = useCallback(() => setOpenBalanceOpen(false), []);
  const handleOpenBalanceSuccess = useCallback(() => {
    setOpenBalanceOpen(false);
    data.retry();
  }, [data]);

  const handleImportOpen = useCallback(() => {
    if (isAsOf) return;
    setImportOpen(true);
  }, [isAsOf]);
  const handleImportClose = useCallback(() => setImportOpen(false), []);
  // #1030 — the first steps' "Enter today's positions" and "Import a file".
  useOpenOnModalParam("opening-balance", handleOpenBalanceOpen);
  useOpenOnModalParam("account-import", handleImportOpen);

  const handleDepositOpen = useCallback(() => {
    if (isAsOf) return;
    setDepositOpen(true);
  }, [isAsOf]);
  const handleDepositClose = useCallback(() => setDepositOpen(false), []);
  const handleDepositSuccess = useCallback(() => {
    setDepositOpen(false);
    data.retry();
  }, [data]);

  const handleWithdrawalOpen = useCallback(() => {
    if (isAsOf) return;
    setWithdrawalOpen(true);
  }, [isAsOf]);
  const handleWithdrawalClose = useCallback(() => setWithdrawalOpen(false), []);
  const handleWithdrawalSuccess = useCallback(() => {
    setWithdrawalOpen(false);
    data.retry();
  }, [data]);

  // #864's mock — dividend modal state (entered from the header)
  const handleDividendOpen = useCallback(() => {
    if (isAsOf) return;
    setDividendOpen(true);
  }, [isAsOf]);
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
    if (isAsOf) return;
    setFreeSharesOpen(true);
  }, [isAsOf]);
  const handleFreeSharesClose = useCallback(() => setFreeSharesOpen(false), []);
  const handleFreeSharesSuccess = useCallback(() => {
    setFreeSharesOpen(false);
    data.retry();
  }, [data]);

  // #864's mock — one-off management-fee modal state (entered from the header).
  const handleManagementFeeOpen = useCallback(() => {
    if (isAsOf) return;
    setManagementFeeOpen(true);
  }, [isAsOf]);
  const handleManagementFeeClose = useCallback(() => setManagementFeeOpen(false), []);
  const handleManagementFeeSuccess = useCallback(() => {
    setManagementFeeOpen(false);
    data.retry();
  }, [data]);

  // #864's mock — interest modal state (entered from the header).
  const handleInterestOpen = useCallback(() => {
    if (isAsOf) return;
    setInterestOpen(true);
  }, [isAsOf]);
  const handleInterestClose = useCallback(() => setInterestOpen(false), []);
  const handleInterestSuccess = useCallback(() => {
    setInterestOpen(false);
    data.retry();
  }, [data]);

  // FEE-011 — recurring fee-schedule modal, opened per holding from its row action.
  const handleFeeScheduleOpen = useCallback(
    (assetId: string, assetName: string) => {
      if (isAsOf) return;
      setFeeScheduleTarget({ assetId, assetName });
    },
    [isAsOf],
  );
  const handleFeeScheduleClose = useCallback(() => setFeeScheduleTarget(null), []);
  const handleFeeScheduleSuccess = useCallback(() => {
    setFeeScheduleTarget(null);
    data.retry();
  }, [data]);

  // SPL-061 — split modal, opened per holding from its row action; MKT-233 — or from an
  // unrecorded split, filled with its date and ratio.
  const handleSplitOpen = useCallback(
    (assetId: string, prefill?: SplitTarget["prefill"]) => {
      if (isAsOf) return;
      const holding = data.holdingDetails.find((h) => h.asset_id === assetId);
      if (!holding) return;
      setSplitTarget({
        assetId: holding.asset_id,
        assetName: holding.asset_name,
        prefill,
      });
    },
    [isAsOf, data.holdingDetails],
  );
  const handleSplitClose = useCallback(() => setSplitTarget(null), []);
  const handleSplitSuccess = useCallback(() => {
    setSplitTarget(null);
    data.retry();
  }, [data]);

  // FRA-010 — the form of a fraction sold for cash, opened per holding from its row action.
  const handleFractionOpen = useCallback(
    (assetId: string) => {
      if (isAsOf) return;
      const holding = data.holdingDetails.find((h) => h.asset_id === assetId);
      if (!holding) return;
      setFractionTarget({ assetId: holding.asset_id, assetName: holding.asset_name });
    },
    [isAsOf, data.holdingDetails],
  );
  const handleFractionClose = useCallback(() => setFractionTarget(null), []);
  const handleFractionSuccess = useCallback(() => {
    setFractionTarget(null);
    data.retry();
  }, [data]);

  // WOF-050 — write-off form, opened per holding from its row action.
  const handleWriteOffOpen = useCallback(
    (target: WriteOffTarget) => {
      if (isAsOf) return;
      setWriteOffTarget(target);
    },
    [isAsOf],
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
      if (isAsOf) return;
      setTransferTarget(target);
    },
    [isAsOf],
  );
  const handleTransferClose = useCallback(() => setTransferTarget(null), []);
  const handleTransferSuccess = useCallback(() => {
    setTransferTarget(null);
    data.retry();
  }, [data]);

  // #619 (window.md § cash-transfer-form) — the cash transfer form, opened from the Cash row.
  const handleCashTransferOpen = useCallback(
    (target: CashTransferTarget) => {
      if (isAsOf) return;
      setCashTransferTarget(target);
    },
    [isAsOf],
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
      if (isAsOf) return;
      const asset = cachedAssets.find((a) => a.id === target.assetId);
      setShareExchangeTarget({
        ...target,
        assetCurrency: asset?.currency ?? target.accountCurrency,
      });
    },
    [isAsOf, cachedAssets],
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
      if (isAsOf) return;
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
    [isAsOf, data.holdingDetails],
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

  // MKT-153/156/157 — toggle whether an asset's price is typed by hand. Calls the
  // block/unblock command, then re-reads the asset list (so the row's typed-by-hand
  // icon flips from the store, mirroring archive/unarchive) and confirms
  // with a snackbar. Errors surface via the snackbar's i18n pipeline.
  const handleTogglePriceRefreshBlocked = useCallback(
    async (assetId: string, currentlyBlocked: boolean) => {
      if (isAsOf) return;
      try {
        const res = currentlyBlocked
          ? await accountDetailsGateway.unblockAssetPriceRefresh(assetId)
          : await accountDetailsGateway.blockAssetPriceRefresh(assetId);
        if (res.status === "ok") {
          await fetchAssets();
          showSnackbar(
            t(
              currentlyBlocked
                ? "mkt.typed_by_hand.success_fetched_automatically"
                : "mkt.typed_by_hand.success_typed_by_hand",
            ),
            "success",
          );
        } else {
          const msg = priceRefreshBlockedErrorToI18n(res.error);
          showSnackbar(t(msg.key, msg.vars), "error");
        }
      } catch (e) {
        logger.error("Failed to toggle price typed by hand", { error: e, assetId });
        showSnackbar(t("error.Unknown"), "error");
      }
    },
    [fetchAssets, showSnackbar, t, isAsOf],
  );

  // MKT-190/197 — fill a holding's price history over the held period, then report
  // the outcome. Several holdings may run at once; each row reads its own flag.
  // reviewer-frontend FP: no data.retry() — the backfill publishes AssetPriceUpdated when it writes, and useAccountDetails re-fetches on it (MKT-194, MKT-036) — see PR #145
  const [backfillingAssetIds, setBackfillingAssetIds] = useState<string[]>([]);
  const handleBackfillPriceHistory = useCallback(
    async (assetId: string) => {
      if (isAsOf) return;
      setBackfillingAssetIds((running) => [...running, assetId]);
      try {
        const res = await accountDetailsGateway.backfillHoldingPriceHistory(accountId, assetId);
        if (res.status === "ok") {
          const message = priceHistoryBackfillOutcomeToMessage(res.data);
          showSnackbar(t(message.key, message.vars), message.variant);
        } else {
          const msg = priceHistoryBackfillErrorToI18n(res.error);
          showSnackbar(t(msg.key, msg.vars), "error");
        }
      } catch (e) {
        logger.error("Failed to backfill price history", { error: e, assetId });
        showSnackbar(t("error.Unknown"), "error");
      } finally {
        setBackfillingAssetIds((running) => running.filter((id) => id !== assetId));
      }
    },
    [accountId, isAsOf, showSnackbar, t],
  );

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
    splitTarget,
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
    handleSplitOpen,
    handleSplitClose,
    handleSplitSuccess,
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
    handleTogglePriceRefreshBlocked,
    backfillingAssetIds,
    handleBackfillPriceHistory,
  };
}
