import { useNavigate } from "@tanstack/react-router";
import { useCallback, useMemo, useState } from "react";
import { isArchivedAccount } from "@/lib/accountChoices";
import { isCashAsset } from "@/lib/cashAsset";
import { isPositiveQuantity } from "@/lib/microUnits";
import { patchModalSearch } from "@/lib/modalSearch";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import { useCachedAssets } from "../gateway";
import { toPriceableAssets } from "../shared/presenter";
import type { ModalTarget, PricedAsset, SellTarget } from "../shared/types";
import { useAccountDetails } from "./useAccountDetails";
import { useCashActions } from "./useCashActions";
import { useHeaderForms } from "./useHeaderForms";
import { useHoldingForms } from "./useHoldingForms";
import { useHoldingPayments } from "./useHoldingPayments";
import { usePriceActions } from "./usePriceActions";

/**
 * Orchestration hook for AccountDetailsView. Bundles the data hook
 * (`useAccountDetails`) with the forms the header, a holding and the cash row
 * open, so the view component stays a thin renderer.
 *
 * Splitting state out of the .tsx avoids the temptation to test the view's
 * orchestration via DOM-level RTL setups; this hook can be unit-tested in
 * isolation.
 */
export function useAccountDetailsView(accountId: string) {
  const navigate = useNavigate();
  // DEM-020 — the demo offers no action that would record.
  const demoOpen = useAppStore(selectDemoOpen);
  const accounts = useAppStore((state) => state.accounts);
  // ACC-061 — nothing is recorded in an archived account.
  const archived = isArchivedAccount(accounts, accountId);
  const readOnly = archived || demoOpen;
  const data = useAccountDetails(accountId);
  const cachedAssets = useCachedAssets();
  const accountCurrency = accounts.find((a) => a.id === accountId)?.currency ?? "";
  // FEE-076 — gate for every % management-fee surface on this view.
  const managementFeesEnabled =
    accounts.find((a) => a.id === accountId)?.management_fees_enabled ?? false;

  // ---------------------------------------------------------------------------
  // Modal targets / open flags
  // ---------------------------------------------------------------------------
  const [buyTarget, setBuyTarget] = useState<ModalTarget | null>(null);
  const [sellTarget, setSellTarget] = useState<SellTarget | null>(null);
  const [historyTarget, setHistoryTarget] = useState<(PricedAsset & { isHeld: boolean }) | null>(
    null,
  );

  // ---------------------------------------------------------------------------
  // Handlers
  // ---------------------------------------------------------------------------
  // ACD-035/036 — open the Add Transaction modal in place via the shell-mounted
  // AddTransactionModalMount (URL-driven), rather than navigating to a page. No
  // cross-feature import: the FAB only mutates URL params. No-op in an archived account.
  const handleAddTransaction = useCallback(() => {
    if (archived) return;
    patchModalSearch(navigate, { modal: "add-transaction", prefillAccountId: accountId });
  }, [navigate, accountId, archived]);

  const handleBuyOpen = useCallback(
    (target: ModalTarget) => {
      if (archived) return;
      setBuyTarget(target);
    },
    [archived],
  );
  const handleBuyClose = useCallback(() => setBuyTarget(null), []);
  const handleBuySuccess = useCallback(() => {
    setBuyTarget(null);
    data.retry();
  }, [data]);

  const handleSellOpen = useCallback(
    (target: SellTarget) => {
      if (archived) return;
      setSellTarget(target);
    },
    [archived],
  );
  const handleSellClose = useCallback(() => setSellTarget(null), []);
  const handleSellSuccess = useCallback(() => {
    setSellTarget(null);
    data.retry();
  }, [data]);

  // MKT-070 — the prices of an active holding's asset, or of a closed position's
  const handlePriceHistory = useCallback(
    (assetId: string) => {
      const asset = cachedAssets.find((a) => a.id === assetId);
      if (!asset) return;
      setHistoryTarget({
        assetId,
        assetName: asset.name,
        assetCurrency: asset.currency,
        isArchived: asset.is_archived,
        isHeld: data.holdingDetails.some((h) => h.asset_id === assetId),
      });
    },
    [cachedAssets, data.holdingDetails],
  );
  const handleHistoryClose = useCallback(() => setHistoryTarget(null), []);

  const headerForms = useHeaderForms({
    isClosedToRecording: archived,
    retry: data.retry,
    holdingDetails: data.holdingDetails,
    cachedAssets,
  });
  const cashActions = useCashActions({ isClosedToRecording: archived, retry: data.retry });

  const holdingForms = useHoldingForms({
    accountId,
    isClosedToRecording: archived,
    retry: data.retry,
    holdingDetails: data.holdingDetails,
  });
  const priceActions = usePriceActions({ accountId, isClosedToRecording: archived });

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
  const holdingPayments = useHoldingPayments({
    isClosedToRecording: archived,
    retry: data.retry,
    activeNonCashHoldings,
    closedHoldings: data.closedHoldings,
    cachedAssets,
  });
  // MKT-011 — priceable holdings for the price modal's asset combobox. Memoized
  // so the stable reference does not thrash the combobox on every parent render
  // (e.g. an AssetPriceUpdated event while the modal is open).
  // MKT-070A — an archived asset takes no price.
  const priceableAssets = useMemo(() => {
    const closedToPrices = new Set(cachedAssets.filter((a) => a.is_archived).map((a) => a.id));
    return toPriceableAssets(data.holdings).filter((a) => !closedToPrices.has(a.assetId));
  }, [data.holdings, cachedAssets]);
  return {
    // Data layer (re-exposed)
    isLoading: data.isLoading,
    error: data.error,
    retry: data.reload,
    summary: data.summary,
    holdings: data.holdings,
    holdingDetails: data.holdingDetails,
    closedHoldings: data.closedHoldings,
    readOnly,
    archived,
    // Derived
    accountCurrency,
    managementFeesEnabled,
    hasNonCashActiveHoldings,
    hasClosedHoldings,
    activeNonCashHoldings,
    priceableAssets,
    // Modal targets / flags
    buyTarget,
    sellTarget,
    historyTarget,
    headerForms,
    holdingForms,
    // Deposit, withdrawal and account fee forms
    ...cashActions,
    // What a holding pays: the dividend's and the return of capital's forms, their candidates
    ...holdingPayments,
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
    ...priceActions,
  };
}
