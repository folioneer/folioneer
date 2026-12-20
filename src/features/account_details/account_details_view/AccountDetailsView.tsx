import { useParams } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  getClosedSectionOpen,
  setClosedSectionOpen as persistClosedSectionOpen,
} from "@/lib/closedSectionStorage";
import { logger } from "@/lib/logger";
import { selectHasExternalProvider, useAppStore } from "@/lib/store";
import { Button } from "@/ui/components/button/Button";
import { FAB } from "@/ui/components/fab/FAB";
import { AccountImportModal } from "../account_import/AccountImportModal";
import { BuyTransactionModal } from "../buy_transaction/BuyTransactionModal";
import { DepositTransactionModal } from "../deposit_transaction/DepositTransactionModal";
import { DividendTransactionModal } from "../dividend_transaction/DividendTransactionModal";
import { FreeSharesModal } from "../free_shares_transaction/FreeSharesModal";
import { InterestModal } from "../interest_transaction/InterestModal";
import { ManagementFeeModal } from "../management_fee_transaction/ManagementFeeModal";
import { OpenBalanceModal } from "../open_balance/OpenBalanceModal";
import { PriceHistoryModal } from "../price_history/PriceHistoryModal";
import { SellTransactionModal } from "../sell_transaction/SellTransactionModal";
import { PINNED_ACTIONS_HEADER, PINNED_ASSET_HEADER } from "../shared/pinnedColumns";
import { performanceColumnKey } from "../shared/presenter";
import { WithdrawalTransactionModal } from "../withdrawal_transaction/WithdrawalTransactionModal";
import { AccountDetailsHeader } from "./AccountDetailsHeader";
import { ClosedHoldingRow } from "./ClosedHoldingRow";
import { HoldingActionForms } from "./HoldingActionForms";
import { HoldingRow } from "./HoldingRow";
import { useAccountDetailsView } from "./useAccountDetailsView";
import { usePinnedScrollbar } from "./usePinnedScrollbar";

export function AccountDetailsView() {
  const { t } = useTranslation();
  const { accountId } = useParams({ from: "/accounts/$accountId" });
  const view = useAccountDetailsView(accountId);
  // MKT-212 — without an External provider nothing here may start a fetch.
  const hasExternalProvider = useAppStore(selectHasExternalProvider);
  const { scrollAreaRef, scrollbarRef, scrollbar } = usePinnedScrollbar();
  // ACD-048 — closed positions section is collapsible; fold state is remembered per account.
  const [closedSectionOpen, setClosedSectionOpen] = useState(() => getClosedSectionOpen(accountId));

  // Restore the remembered fold state when switching to another account without a remount.
  useEffect(() => {
    setClosedSectionOpen(getClosedSectionOpen(accountId));
  }, [accountId]);

  const toggleClosedSection = useCallback(() => {
    const next = !closedSectionOpen;
    setClosedSectionOpen(next);
    persistClosedSectionOpen(accountId, next);
  }, [accountId, closedSectionOpen]);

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
              {/* CSH-095 — active holdings table; the Cash row is always present
                  (even at €0), so this table always renders. */}
              <div className="w-max min-w-full bg-m3-surface-container-low">
                <table id="holdings-table" className="w-full border-collapse">
                  <thead className="sticky top-0 bg-m3-surface-container z-20">
                    <tr>
                      <th className={`m3-th ${PINNED_ACTIONS_HEADER}`}>
                        {t("transaction.column_actions")}
                      </th>
                      <th className={`m3-th ${PINNED_ASSET_HEADER}`}>
                        {t("account_details.column_asset")}
                      </th>
                      <th className="m3-th text-right">{t("account_details.column_quantity")}</th>
                      <th className="m3-th text-right">{t("account_details.column_avg_price")}</th>
                      {/* SEL-042 — Realized P&L column */}
                      <th className="m3-th text-right">
                        {t("account_details.column_realized_pnl")}
                      </th>
                      {/* MKT-030 — Current price column */}
                      <th className="m3-th text-right">
                        {t("account_details.column_current_price")}
                      </th>
                      {/* MKT-143 — Current value column */}
                      <th className="m3-th text-right">
                        {t("account_details.column_current_value")}
                      </th>
                      {/* ACD-052 — Weight % column */}
                      <th className="m3-th text-right">{t("account_details.column_weight_pct")}</th>
                      {/* MKT-032/034 — Unrealized P&L column */}
                      <th className="m3-th text-right">
                        {t("account_details.column_unrealized_pnl")}
                      </th>
                      {/* MKT-035 / ACD-054 — Performance % column; the header
                          reflects the selected period */}
                      <th className="m3-th text-right">
                        {t(performanceColumnKey(view.perfPeriod))}
                      </th>
                      {/* DIV-072 — Dividends received column */}
                      <th className="m3-th text-right">
                        {t("account_details.column_dividends_received")}
                      </th>
                      {/* DIV-072 — Total return % column */}
                      <th className="m3-th text-right">
                        {t("account_details.column_total_return_pct")}
                      </th>
                      {/* FEE-052 — Management fees deducted column; hidden when the
                          account has the mechanism disabled (FEE-076) */}
                      {view.managementFeesEnabled && (
                        <th className="m3-th text-right">
                          {t("account_details.column_management_fees")}
                        </th>
                      )}
                    </tr>
                  </thead>
                  <tbody>
                    {view.holdings.map((row) => (
                      <HoldingRow
                        key={row.assetId}
                        row={row}
                        accountId={accountId}
                        onBuy={view.handleBuyOpen}
                        onSell={view.handleSellOpen}
                        onWriteOff={view.handleWriteOffOpen}
                        onTransfer={view.handleTransferOpen}
                        onTransferCash={view.handleCashTransferOpen}
                        onShareExchange={view.handleShareExchangeOpen}
                        onPriceHistory={view.handlePriceHistory}
                        onDeposit={view.handleDepositOpen}
                        onWithdraw={view.handleWithdrawalOpen}
                        onTogglePriceRefreshBlocked={
                          hasExternalProvider ? view.handleTogglePriceRefreshBlocked : undefined
                        }
                        onBackfillPriceHistory={
                          hasExternalProvider ? view.handleBackfillPriceHistory : undefined
                        }
                        isBackfillingPriceHistory={view.backfillingAssetIds.includes(row.assetId)}
                        onManageFee={
                          view.managementFeesEnabled ? view.handleFeeScheduleOpen : undefined
                        }
                        onSplit={view.handleSplitOpen}
                        onSplitMark={view.handleSplitMark}
                        onFraction={view.handleFractionOpen}
                        onNote={view.handleHoldingNoteOpen}
                        onLots={view.showsLots ? view.handleLotsOpen : undefined}
                        showManagementFees={view.managementFeesEnabled}
                        perfPeriod={view.perfPeriod}
                        readOnly={view.readOnly}
                      />
                    ))}
                  </tbody>
                </table>
              </div>

              {/* ACD-034 / CSH-098 — asset-positions empty message; the Cash row is
                  excluded from the count, so a cash-only account still reads "No positions yet" */}
              {!view.hasNonCashActiveHoldings && (
                <div className="flex flex-col items-center justify-center gap-4 py-8">
                  <p className="text-m3-on-surface-variant italic">
                    {t(
                      view.summary?.isAllClosed
                        ? "account_details.empty_all_closed"
                        : "account_details.empty_no_positions",
                    )}
                  </p>
                </div>
              )}

              {/* ACD-048 — Closed positions section (collapsible) */}
              {/* TODO-022 — as wide as the window so it stays put while the active table
                  scrolls; when its own columns need more, it scrolls with the rest. */}
              {view.hasClosedHoldings && (
                <div
                  id="closed-holdings-section"
                  className={`mt-2 min-w-max ${scrollbar.closedStaysPut ? "sticky left-0" : ""} ${
                    scrollbar.viewportWidth === 0 ? "w-full" : ""
                  }`}
                  style={
                    scrollbar.viewportWidth === 0 ? undefined : { width: scrollbar.viewportWidth }
                  }
                >
                  <button
                    type="button"
                    id="account-closed-positions-toggle"
                    aria-expanded={closedSectionOpen}
                    onClick={toggleClosedSection}
                    className="w-full flex items-center px-6 py-3 bg-m3-surface-container-high text-left hover:bg-m3-surface-container-highest"
                  >
                    {/* TODO-001 — the label stays in view while the tables scroll sideways */}
                    <span className="sticky left-6 flex items-center gap-2">
                      <ChevronDown
                        size={16}
                        className={`text-m3-on-surface-variant transition-transform ${
                          closedSectionOpen ? "" : "-rotate-90"
                        }`}
                      />
                      <h3 className="text-sm font-semibold text-m3-on-surface-variant uppercase tracking-wide">
                        {t("account_details.closed_positions_header")}
                      </h3>
                    </span>
                  </button>
                  {closedSectionOpen && (
                    <table className="w-full border-collapse">
                      <thead className="sticky top-0 bg-m3-surface-container z-20">
                        <tr>
                          <th className={`m3-th ${PINNED_ACTIONS_HEADER}`}>
                            {t("transaction.column_actions")}
                          </th>
                          {/* TODO-021 — as wide as its content, like the rows' Asset cell */}
                          <th className={`m3-th ${PINNED_ASSET_HEADER} w-px whitespace-nowrap`}>
                            {t("account_details.column_asset")}
                          </th>
                          {/* ACD-049 — P&L and last sold date */}
                          <th className="m3-th text-right">
                            {t("account_details.column_realized_pnl")}
                          </th>
                          {/* DIV-073 — dividends received + total revenues */}
                          <th className="m3-th text-right">
                            {t("account_details.column_dividends_received")}
                          </th>
                          <th className="m3-th text-right">
                            {t("account_details.column_total_revenues")}
                          </th>
                          <th className="m3-th text-right">
                            {t("account_details.column_closed_on")}
                          </th>
                        </tr>
                      </thead>
                      <tbody>
                        {view.closedHoldings.map((row) => (
                          <ClosedHoldingRow
                            key={row.assetId}
                            row={row}
                            accountId={accountId}
                            onBackfillPriceHistory={
                              view.readOnly || !hasExternalProvider
                                ? undefined
                                : view.handleBackfillPriceHistory
                            }
                            isBackfillingPriceHistory={view.backfillingAssetIds.includes(
                              row.assetId,
                            )}
                          />
                        ))}
                      </tbody>
                    </table>
                  )}
                </div>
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
          holding={view.historyTarget}
          accountId={accountId}
          priceableAssets={view.priceableAssets}
        />
      )}

      {/* IMP — Mounted only while open: each opening starts from picking a file. */}
      {view.importOpen && (
        <AccountImportModal
          onClose={view.handleImportClose}
          accountId={accountId}
          accountName={view.summary?.accountName ?? ""}
          accountCurrency={view.accountCurrency}
        />
      )}

      {/* #864's mock — Open balance modal (account pre-filled, user picks asset inside) */}
      <OpenBalanceModal
        isOpen={view.openBalanceOpen}
        onClose={view.handleOpenBalanceClose}
        accountId={accountId}
        accountName={view.summary?.accountName ?? ""}
        assetId=""
        assetName=""
        onSubmitSuccess={view.handleOpenBalanceSuccess}
      />

      {/* CSH-022 — Deposit modal. Mounted only while open so the hook re-seeds the
          date from the stored last-operation date on every open (matches the
          buy/sell/dividend modals). */}
      {view.depositOpen && (
        <DepositTransactionModal
          isOpen
          onClose={view.handleDepositClose}
          accountId={accountId}
          accountName={view.summary?.accountName ?? ""}
          accountCurrency={view.accountCurrency}
          onSubmitSuccess={view.handleDepositSuccess}
        />
      )}

      {/* CSH-032 — Withdrawal modal. Mounted only while open (see deposit note). */}
      {view.withdrawalOpen && (
        <WithdrawalTransactionModal
          isOpen
          onClose={view.handleWithdrawalClose}
          accountId={accountId}
          accountName={view.summary?.accountName ?? ""}
          accountCurrency={view.accountCurrency}
          onSubmitSuccess={view.handleWithdrawalSuccess}
        />
      )}

      {/* #864's mock, #734's mock — Dividend modal (paying asset chosen inside) */}
      {view.dividendOpen && (
        <DividendTransactionModal
          isOpen
          onClose={view.handleDividendClose}
          accountId={accountId}
          accountCurrency={view.accountCurrency}
          heldAssets={view.dividendPayingAssets}
          onSubmitSuccess={view.handleDividendSuccess}
          onRecorded={view.handleDividendRecorded}
        />
      )}

      {/* #864's mock, FSD-020 — Free-shares modal (distributing asset chosen inside) */}
      {view.freeSharesOpen && (
        <FreeSharesModal
          isOpen
          onClose={view.handleFreeSharesClose}
          accountId={accountId}
          heldAssets={view.activeNonCashHoldings}
          accountCurrency={view.accountCurrency}
          onSubmitSuccess={view.handleFreeSharesSuccess}
        />
      )}

      {/* #864's mock, FEE-011 — one-off management-fee modal (charged asset chosen inside) */}
      {view.managementFeeOpen && (
        <ManagementFeeModal
          isOpen
          onClose={view.handleManagementFeeClose}
          accountId={accountId}
          heldAssets={view.activeNonCashHoldings}
          onSubmitSuccess={view.handleManagementFeeSuccess}
        />
      )}

      {/* #864's mock, INT-020 — interest modal (credited asset chosen inside, cash line included) */}
      {view.interestOpen && (
        <InterestModal
          isOpen
          onClose={view.handleInterestClose}
          accountId={accountId}
          heldAssets={view.interestEligibleHoldings}
          onSubmitSuccess={view.handleInterestSuccess}
        />
      )}

      {/* The forms a holding row's actions open (split, fraction, write-off, transfer…) */}
      <HoldingActionForms accountId={accountId} view={view} />

      {/* ACD-035/036 — add-transaction entry point is a global FAB (replaces the
          former contextual "Add Transaction" buttons in the header / empty states).
          Hidden in the read-only as-of view. */}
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
