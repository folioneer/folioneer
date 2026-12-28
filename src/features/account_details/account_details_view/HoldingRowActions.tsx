import {
  ArrowRightLeft,
  CalendarSync,
  Hand,
  History,
  Layers,
  Minus,
  PackageMinus,
  Percent,
  Plus,
  RefreshCw,
  Replace,
  Scissors,
  ScrollText,
  Slice,
  StickyNote,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { IconButton } from "@/ui/components/button/IconButton";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import { type HoldingRowActionHandlers, useHoldingRowActions } from "./useHoldingRowActions";

type HoldingRowActionsProps = HoldingRowActionHandlers & {
  row: HoldingRowViewModel;
  accountId: string;
  /** MKT-190 — true while this holding's backfill runs. */
  isBackfillingPriceHistory: boolean;
  /** Nothing is recorded here (an archived account, the demo): no action that records. */
  readOnly: boolean;
};

/** The actions of a holding's row, in the order its cell shows them. */
export function HoldingRowActions({
  row,
  accountId,
  isBackfillingPriceHistory,
  readOnly,
  ...handlers
}: HoldingRowActionsProps) {
  const { t } = useTranslation();
  const {
    onWriteOff,
    onTransfer,
    onShareExchange,
    onTogglePriceRefreshBlocked,
    onBackfillPriceHistory,
    onManageFee,
    onSplit,
    onFraction,
    onNote,
    onLots,
  } = handlers;
  const {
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
  } = useHoldingRowActions(row, accountId, handlers);

  return (
    <div className="grid grid-flow-col grid-rows-2 gap-1 justify-start">
      {/* Where nothing is recorded: Buy/Sell/price-history/backfill/typed-by-hand toggle are hidden. */}
      {!readOnly && (
        <>
          {/* TRX-041 — Buy modal from holding row */}
          <IconButton
            icon={<Plus size={16} />}
            variant="success"
            size="sm"
            tooltip
            id={`action-buy-${row.assetId}`}
            aria-label={t("transaction.action_buy")}
            onClick={handleBuy}
          />
          {/* SEL-010 — Sell button; disabled when asset is archived (SEL-037) */}
          <IconButton
            icon={<Minus size={16} />}
            variant="error"
            size="sm"
            tooltip
            id={`action-sell-${row.assetId}`}
            aria-label={t("transaction.action_sell")}
            onClick={handleSell}
            disabled={isArchived}
          />
          {/* WOF-050 — Write-off action, after Sell (non-cash active rows; hidden for archived assets) */}
          {onWriteOff && !isArchived && (
            <IconButton
              icon={<PackageMinus size={16} />}
              size="sm"
              tooltip
              id={`action-write-off-${row.assetId}`}
              aria-label={t("transaction.action_write_off")}
              onClick={handleWriteOff}
            />
          )}
          {/* TRF-050 — Transfer action, after Write off, while another account exists */}
          {onTransfer && !isArchived && hasOtherAccount && (
            <IconButton
              icon={<ArrowRightLeft size={16} />}
              size="sm"
              tooltip
              id={`action-transfer-${row.assetId}`}
              aria-label={t("transaction.action_transfer")}
              onClick={handleTransfer}
            />
          )}
          {/* #521 — Exchange action, after Transfer (non-cash active rows; hidden for archived assets) */}
          {onShareExchange && !isArchived && (
            <IconButton
              icon={<Replace size={16} />}
              size="sm"
              tooltip
              id={`action-share-exchange-${row.assetId}`}
              aria-label={t("share_exchange.action")}
              onClick={handleShareExchange}
            />
          )}
          {/* SPL-061 — Split action (non-cash active rows; hidden for archived assets) */}
          {onSplit && !isArchived && (
            <IconButton
              icon={<Scissors size={16} />}
              size="sm"
              tooltip
              id={`action-split-${row.assetId}`}
              aria-label={t("transaction.action_split")}
              onClick={handleSplit}
            />
          )}
          {/* FRA-010 — a fraction sold for cash, recorded on its own (as Split: non-cash active rows) */}
          {onFraction && !isArchived && (
            <IconButton
              icon={<Slice size={16} />}
              size="sm"
              tooltip
              id={`action-fraction-${row.assetId}`}
              aria-label={t("fraction.action")}
              onClick={handleFraction}
            />
          )}
          {/* HNO-042 — Note action (non-cash rows, archived ones included) */}
          {onNote && (
            <IconButton
              icon={<StickyNote size={16} />}
              size="sm"
              tooltip
              id={`action-note-${row.assetId}`}
              aria-label={t("account_details.action_note")}
              onClick={handleNote}
            />
          )}
          {/* #515 (the validated mock) — the holding's lots, on an account under FIFO */}
          {onLots && (
            <IconButton
              icon={<Layers size={16} />}
              size="sm"
              tooltip
              id={`action-lots-${row.assetId}`}
              aria-label={t("lots.action")}
              onClick={() => onLots(row.assetId)}
            />
          )}
          {/* MKT-070 — Price history button (active holdings only); add-price lives inside */}
          {row.canEnterPrice && (
            <IconButton
              icon={<History size={16} />}
              size="sm"
              tooltip
              id={`action-price-history-${row.assetId}`}
              aria-label={t("account_details.action_price_history")}
              onClick={handlePriceHistory}
            />
          )}
          {/* MKT-190 — fill the price history of the period the account held the asset */}
          {onBackfillPriceHistory && (
            <IconButton
              icon={<CalendarSync size={16} />}
              size="sm"
              tooltip
              id={`action-backfill-price-history-${row.assetId}`}
              aria-label={t("mkt.backfill.action")}
              onClick={handleBackfillPriceHistory}
              disabled={isBackfillingPriceHistory}
              className={isBackfillingPriceHistory ? "animate-pulse" : ""}
            />
          )}
          {/* MKT-153 — typed by hand, or fetched automatically (ADR-014); the icon is
              the state, the name the action */}
          {onTogglePriceRefreshBlocked && (
            <IconButton
              icon={isPriceRefreshBlocked ? <Hand size={16} /> : <RefreshCw size={16} />}
              size="sm"
              tooltip
              id={`action-toggle-price-refresh-${row.assetId}`}
              aria-label={t(
                isPriceRefreshBlocked
                  ? "mkt.typed_by_hand.action_fetch_automatically"
                  : "mkt.typed_by_hand.action_type_by_hand",
              )}
              onClick={handleTogglePriceRefreshBlocked}
            />
          )}
          {/* FEE-011 — manage the recurring management-fee schedule for this holding */}
          {onManageFee && (
            <IconButton
              icon={<Percent size={16} />}
              size="sm"
              tooltip
              id={`action-manage-fee-${row.assetId}`}
              aria-label={t("account_details.action_manage_fee")}
              onClick={handleManageFee}
            />
          )}
        </>
      )}
      <IconButton
        icon={<ScrollText size={16} />}
        size="sm"
        tooltip
        id={`action-view-transactions-${row.assetId}`}
        aria-label={t("transaction.list_title")}
        onClick={handleViewTransactions}
      />
    </div>
  );
}
