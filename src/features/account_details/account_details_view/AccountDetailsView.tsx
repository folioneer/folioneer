import { useParams } from "@tanstack/react-router";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { selectHasExternalProvider, useAppStore } from "@/lib/store";
import { Button } from "@/ui/components/button/Button";
import { FAB } from "@/ui/components/fab/FAB";
import { BuyTransactionModal } from "../buy_transaction/BuyTransactionModal";
import { PriceHistoryModal } from "../price_history/PriceHistoryModal";
import { SellTransactionModal } from "../sell_transaction/SellTransactionModal";
import { AccountDetailsHeader } from "./AccountDetailsHeader";
import { CashActionForms } from "./CashActionForms";
import { ClosedPositions } from "./ClosedPositions";
import { EmptyPositions } from "./EmptyPositions";
import { HeaderForms } from "./HeaderForms";
import { HoldingActionForms } from "./HoldingActionForms";
import { HoldingPaymentForms } from "./HoldingPaymentForms";
import { HoldingsTable } from "./HoldingsTable";
import { useAccountDetailsView } from "./useAccountDetailsView";
import { usePinnedScrollbar } from "./usePinnedScrollbar";
import { useReachedHolding } from "./useReachedHolding";

export function AccountDetailsView() {
  const { t } = useTranslation();
  const { accountId } = useParams({ from: "/accounts/$accountId" });
  const view = useAccountDetailsView(accountId);
  // MKT-212 — without an External provider nothing here may start a fetch.
  const hasExternalProvider = useAppStore(selectHasExternalProvider);
  const { scrollAreaRef, scrollbarRef, scrollbar } = usePinnedScrollbar();
  useReachedHolding(accountId, !view.isLoading && !view.error);

  useEffect(() => {
    logger.info("[AccountDetailsView] mounted");
  }, []);

  return (
    <div className="flex h-full flex-col gap-4 overflow-hidden py-2 px-2">
      <div className="flex-1 flex flex-col min-w-0 bg-m3-surface-container rounded-[28px] shadow-elevation-1 overflow-hidden">
        <AccountDetailsHeader accountId={accountId} view={view} />

        {/* Content — TODO-022: its horizontal scrollbar is the one rendered below the area */}
        <div
          id="holdings-scroll-area"
          ref={scrollAreaRef}
          className="pinned-scroll-area flex-1 overflow-auto"
        >
          {view.isLoading ? (
            /* ACD-037 — loading skeletons */
            <div className="animate-pulse p-4 space-y-3">
              {[1, 2, 3].map((i) => (
                <div key={i} className="h-10 bg-m3-surface-variant rounded-lg" />
              ))}
            </div>
          ) : view.error ? (
            /* ACD-038 — error state */
            <div className="flex flex-col items-center justify-center h-full gap-3 py-12">
              <span className="text-m3-error text-sm">{t("account_details.error_load")}</span>
              <Button id="account-details-retry" variant="secondary" size="sm" onClick={view.retry}>
                {t("action.retry")}
              </Button>
            </div>
          ) : (
            <div className="flex flex-col w-max min-w-full">
              <HoldingsTable accountId={accountId} view={view} />

              {!view.hasNonCashActiveHoldings && (
                <EmptyPositions
                  isAllClosed={view.summary?.isAllClosed ?? false}
                  readOnly={view.readOnly}
                  width={scrollbar.viewportWidth}
                />
              )}

              {view.hasClosedHoldings && (
                <ClosedPositions accountId={accountId} view={view} scrollbar={scrollbar} />
              )}
            </div>
          )}
        </div>
        {/* TODO-022 — the scrollbar of the columns that move: its track starts where the pinned
            block ends. The content area above still scrolls natively, so this one is a
            pointer affordance only and stays out of the tab order and the accessibility tree. */}
        <div
          id="holdings-scrollbar"
          ref={scrollbarRef}
          aria-hidden="true"
          hidden={!scrollbar.visible}
          className="pinned-scrollbar flex-none overflow-x-auto overflow-y-hidden"
          style={{ marginLeft: scrollbar.trackOffset }}
        >
          <div className="h-px" style={{ width: scrollbar.spacerWidth }} />
        </div>
      </div>

      {/* TRX-041 — Buy modal from holding row */}
      {view.buyTarget && (
        <BuyTransactionModal
          isOpen
          onClose={view.handleBuyClose}
          accountId={accountId}
          accountName={view.buyTarget.accountName}
          assetId={view.buyTarget.assetId}
          assetName={view.buyTarget.assetName}
          assetCurrency={view.buyTarget.assetCurrency}
          showExchangeRate={view.buyTarget.showExchangeRate}
          onSubmitSuccess={view.handleBuySuccess}
        />
      )}

      {/* SEL-010 — Sell modal */}
      {view.sellTarget && (
        <SellTransactionModal
          isOpen
          onClose={view.handleSellClose}
          accountId={accountId}
          accountName={view.sellTarget.accountName}
          assetId={view.sellTarget.assetId}
          assetName={view.sellTarget.assetName}
          assetReference={view.sellTarget.assetReference}
          assetCurrency={view.sellTarget.assetCurrency}
          holdingQuantity={view.sellTarget.holdingQuantity}
          showExchangeRate={view.sellTarget.showExchangeRate}
          onSubmitSuccess={view.handleSellSuccess}
        />
      )}

      {/* MKT-072 — Price history modal (price entry lives inside via "Add price") */}
      {view.historyTarget && (
        <PriceHistoryModal
          isOpen
          onClose={view.handleHistoryClose}
          asset={view.historyTarget}
          // MKT-075A — a closed position gives a price for its asset alone.
          accountId={view.historyTarget.isHeld ? accountId : null}
          priceableAssets={view.historyTarget.isHeld ? view.priceableAssets : [view.historyTarget]}
          onTogglePriceRefreshBlocked={
            hasExternalProvider ? view.handleTogglePriceRefreshBlocked : undefined
          }
          onBackfillPriceHistory={hasExternalProvider ? view.handleBackfillPriceHistory : undefined}
          isBackfilling={view.backfillingAssetIds.includes(view.historyTarget.assetId)}
        />
      )}

      <HeaderForms accountId={accountId} view={view} />

      <CashActionForms accountId={accountId} view={view} />

      <HoldingPaymentForms accountId={accountId} view={view} />

      {/* The forms a holding row's actions open (split, fraction, write-off, transfer…) */}
      <HoldingActionForms
        accountId={accountId}
        accountCurrency={view.accountCurrency}
        forms={view.holdingForms}
      />

      {/* ACD-035/036 — add-transaction entry point is a global FAB (replaces the
          former contextual "Add Transaction" buttons in the header / empty states).
          Hidden where nothing is recorded. */}
      {!view.readOnly && (
        <FAB
          id="account-details-add-transaction-fab"
          onClick={view.handleAddTransaction}
          label={t("account_details.add_transaction")}
        />
      )}
    </div>
  );
}
