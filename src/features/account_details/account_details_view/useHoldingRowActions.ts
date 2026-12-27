import { useNavigate } from "@tanstack/react-router";
import { type KeyboardEvent, useCallback } from "react";
import { otherAccounts } from "@/lib/accountChoices";
import { patchModalSearch } from "@/lib/modalSearch";
import { useCachedAccounts, useCachedAssets } from "../gateway";
import { holdingModalTarget } from "../shared/holdingModalTarget";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import type {
  ModalTarget,
  SellTarget,
  SplitTarget,
  TransferTarget,
  WriteOffTarget,
} from "../shared/types";

/** What the actions of a holding's row open, as the view gives them. */
export type HoldingRowActionHandlers = {
  onBuy: (target: ModalTarget) => void;
  onSell: (target: SellTarget) => void;
  /** WOF-050 — open the write-off form for this holding. */
  onWriteOff?: (target: WriteOffTarget) => void;
  /** TRF-050 — open the transfer form for this holding. */
  onTransfer?: (target: TransferTarget) => void;
  /** #521 (window.md § share-exchange-form) — open the share exchange form for this holding. */
  onShareExchange?: (target: TransferTarget) => void;
  onPriceHistory: (assetId: string) => void;
  /** MKT-153/156 — toggle whether the asset's price is typed by hand (`price_refresh_blocked`). */
  onTogglePriceRefreshBlocked?: (assetId: string, currentlyBlocked: boolean) => void;
  /** MKT-190 — fill the asset's price history over the period the account held it. */
  onBackfillPriceHistory?: (assetId: string) => void;
  /** FEE-011 — open the recurring fee-schedule modal for this holding. */
  onManageFee?: (assetId: string, assetName: string) => void;
  /** SPL-061 — open the stock-split modal for this holding; MKT-233 — filled with an
   *  unrecorded split's date and ratio when one is given. */
  onSplit?: (assetId: string, prefill?: SplitTarget["prefill"]) => void;
  /** FRA-010 — open the form of a fraction sold for cash, recorded on its own. */
  onFraction?: (assetId: string) => void;
  /** HNO-042 — open the holding-note modal for this holding. */
  onNote?: (assetId: string) => void;
  /** #515 (the validated mock) — open this holding's lots; absent when the account has none. */
  onLots?: (assetId: string) => void;
};

/** Opens the transactions of one asset in the account. */
export function useViewTransactions(accountId: string, assetId: string) {
  const navigate = useNavigate();
  return useCallback(() => {
    navigate({
      to: "/accounts/$accountId/transactions/$assetId",
      params: { accountId, assetId },
      search: { pendingTransactionAssetId: undefined },
    });
  }, [navigate, accountId, assetId]);
}

/**
 * Opens the (router-driven) Edit Asset modal from a holding's row, on a double-click or on
 * Enter; archived assets are not editable, mirroring the disabled edit affordance.
 */
export function useOpenAssetDetail(assetId: string, isArchived: boolean) {
  const navigate = useNavigate();
  const handleOpenAssetDetail = useCallback(() => {
    if (isArchived) return;
    patchModalSearch(navigate, { modal: "edit-asset", editAssetId: assetId });
  }, [navigate, assetId, isArchived]);

  // Keyboard parity with the double-click affordance: Enter on the focused row
  // opens the Edit Asset modal. Enter bubbling up from an inner interactive
  // element (action buttons, links) is never treated as a row action.
  const handleRowKeyDown = useCallback(
    (event: KeyboardEvent<HTMLTableRowElement>) => {
      if (event.key !== "Enter" || event.defaultPrevented) return;
      if ((event.target as HTMLElement).closest("button, a, input, select, textarea")) return;
      event.preventDefault();
      handleOpenAssetDetail();
    },
    [handleOpenAssetDetail],
  );
  return { handleOpenAssetDetail, handleRowKeyDown };
}

/**
 * FXR-012 — opens the Record-FX-rate modal pre-filled with the foreign asset's
 * currency → the account currency, via the shell URL-modal mount (no cross-
 * feature import). `fxFrom` is the asset currency; `fxTo` the account currency.
 */
export function useRecordFxRate(accountId: string, assetCurrency: string) {
  const navigate = useNavigate();
  const accounts = useCachedAccounts();
  return useCallback(() => {
    const account = accounts.find((a) => a.id === accountId);
    patchModalSearch(navigate, {
      modal: "record-fx-rate",
      fxFrom: assetCurrency,
      fxTo: account?.currency ?? "",
    });
  }, [navigate, accounts, accountId, assetCurrency]);
}

/** What each action of a holding's row opens, and what decides which actions it offers. */
export function useHoldingRowActions(
  row: HoldingRowViewModel,
  accountId: string,
  {
    onBuy,
    onSell,
    onWriteOff,
    onTransfer,
    onShareExchange,
    onPriceHistory,
    onTogglePriceRefreshBlocked,
    onBackfillPriceHistory,
    onManageFee,
    onSplit,
    onFraction,
    onNote,
  }: HoldingRowActionHandlers,
) {
  const assets = useCachedAssets();
  const accounts = useCachedAccounts();

  const buildTarget = useCallback(
    (): ModalTarget =>
      holdingModalTarget(
        row,
        accounts.find((a) => a.id === accountId),
        accountId,
        assets.find((a) => a.id === row.assetId),
      ),
    [assets, accounts, accountId, row],
  );

  const handleBuy = useCallback(() => {
    onBuy(buildTarget());
  }, [onBuy, buildTarget]);

  const handleSell = useCallback(() => {
    onSell({
      ...buildTarget(),
      assetReference: row.assetReference,
      holdingQuantity: row.heldQuantity,
    });
  }, [onSell, buildTarget, row.assetReference, row.heldQuantity]);

  const handleWriteOff = useCallback(() => {
    onWriteOff?.({
      assetId: row.assetId,
      assetName: row.assetName,
      assetReference: row.assetReference,
      heldQuantity: row.heldQuantity,
      averagePriceMicro: row.averagePriceMicro,
    });
  }, [onWriteOff, row]);

  // TRF-050 — the transfer form needs the sending account's name and currency.
  const sendingAccount = accounts.find((a) => a.id === accountId);
  const hasOtherAccount = otherAccounts(accounts, accountId).length > 0;
  const handleTransfer = useCallback(() => {
    onTransfer?.({
      assetId: row.assetId,
      assetName: row.assetName,
      assetReference: row.assetReference,
      heldQuantity: row.heldQuantity,
      averagePriceMicro: row.averagePriceMicro,
      accountName: sendingAccount?.name ?? "",
      accountCurrency: sendingAccount?.currency ?? "",
    });
  }, [onTransfer, row, sendingAccount]);
  const handleShareExchange = useCallback(() => {
    onShareExchange?.({
      assetId: row.assetId,
      assetName: row.assetName,
      assetReference: row.assetReference,
      heldQuantity: row.heldQuantity,
      averagePriceMicro: row.averagePriceMicro,
      accountName: sendingAccount?.name ?? "",
      accountCurrency: sendingAccount?.currency ?? "",
    });
  }, [onShareExchange, row, sendingAccount]);

  const handleViewTransactions = useViewTransactions(accountId, row.assetId);

  const handlePriceHistory = useCallback(() => {
    onPriceHistory(row.assetId);
  }, [onPriceHistory, row.assetId]);

  const handleBackfillPriceHistory = useCallback(() => {
    onBackfillPriceHistory?.(row.assetId);
  }, [onBackfillPriceHistory, row.assetId]);

  const handleManageFee = useCallback(() => {
    onManageFee?.(row.assetId, row.assetName);
  }, [onManageFee, row.assetId, row.assetName]);

  const handleSplit = useCallback(() => {
    onSplit?.(row.assetId);
  }, [onSplit, row.assetId]);

  const handleFraction = useCallback(() => {
    onFraction?.(row.assetId);
  }, [onFraction, row.assetId]);

  const handleNote = useCallback(() => {
    onNote?.(row.assetId);
  }, [onNote, row.assetId]);

  const asset = assets.find((a) => a.id === row.assetId);
  const isArchived = asset?.is_archived ?? false;
  const isPriceRefreshBlocked = asset?.price_refresh_blocked ?? false;

  const handleTogglePriceRefreshBlocked = useCallback(() => {
    onTogglePriceRefreshBlocked?.(row.assetId, isPriceRefreshBlocked);
  }, [onTogglePriceRefreshBlocked, row.assetId, isPriceRefreshBlocked]);

  return {
    isArchived,
    isPriceRefreshBlocked,
    hasOtherAccount,
    handleBuy,
    handleSell,
    handleWriteOff,
    handleTransfer,
    handleShareExchange,
    handleViewTransactions,
    handlePriceHistory,
    handleBackfillPriceHistory,
    handleManageFee,
    handleSplit,
    handleFraction,
    handleNote,
    handleTogglePriceRefreshBlocked,
  };
}
