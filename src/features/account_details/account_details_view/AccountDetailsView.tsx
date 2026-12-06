import { useNavigate, useParams } from "@tanstack/react-router";
import {
  ChevronDown,
  Coins,
  FileUp,
  Gift,
  Percent,
  PlusCircle,
  RefreshCw,
  RotateCcw,
  ScrollText,
  Sprout,
  TrendingUp,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  getClosedSectionOpen,
  setClosedSectionOpen as persistClosedSectionOpen,
} from "@/lib/closedSectionStorage";
import { logger } from "@/lib/logger";
import { PERF_PERIODS, type StoredPerfPeriod } from "@/lib/perfPeriodStorage";
import { selectHasExternalProvider, useAppStore } from "@/lib/store";
import { Button } from "@/ui/components/button/Button";
import { IconButton } from "@/ui/components/button/IconButton";
import { WarningChip } from "@/ui/components/chip/WarningChip";
import { FAB } from "@/ui/components/fab/FAB";
import { DateField } from "@/ui/components/field/DateField";
import { AccountImportModal } from "../account_import/AccountImportModal";
import { BuyTransactionModal } from "../buy_transaction/BuyTransactionModal";
import { CashTransferModal } from "../cash_transfer_transaction/CashTransferModal";
import { DepositTransactionModal } from "../deposit_transaction/DepositTransactionModal";
import { DividendTransactionModal } from "../dividend_transaction/DividendTransactionModal";
import { FeeScheduleModal } from "../fee_schedule/FeeScheduleModal";
import { FractionModal } from "../fraction_transaction/FractionModal";
import { FreeSharesModal } from "../free_shares_transaction/FreeSharesModal";
import { HoldingLotsModal } from "../holding_lots/HoldingLotsModal";
import { HoldingNoteModal } from "../holding_note/HoldingNoteModal";
import { InterestModal } from "../interest_transaction/InterestModal";
import { ManagementFeeModal } from "../management_fee_transaction/ManagementFeeModal";
import { OpenBalanceModal } from "../open_balance/OpenBalanceModal";
import { PriceHistoryModal } from "../price_history/PriceHistoryModal";
import { useRefreshAccountPrices } from "../refresh_prices/useRefreshAccountPrices";
import { SellTransactionModal } from "../sell_transaction/SellTransactionModal";
import { ShareExchangeModal } from "../share_exchange_transaction/ShareExchangeModal";
import { PINNED_ACTIONS_HEADER, PINNED_ASSET_HEADER } from "../shared/pinnedColumns";
import { performanceColumnKey } from "../shared/presenter";
import { SplitModal } from "../split_transaction/SplitModal";
import { TransferModal } from "../transfer_transaction/TransferModal";
import { WithdrawalTransactionModal } from "../withdrawal_transaction/WithdrawalTransactionModal";
import { WriteOffModal } from "../write_off_transaction/WriteOffModal";
import { ClosedHoldingRow } from "./ClosedHoldingRow";
import { HoldingRow } from "./HoldingRow";
import { useAccountDetailsView } from "./useAccountDetailsView";
import { usePinnedScrollbar } from "./usePinnedScrollbar";

export function AccountDetailsView() {
  const { t } = useTranslation();
  const { accountId } = useParams({ from: "/accounts/$accountId" });
  const navigate = useNavigate();
  const view = useAccountDetailsView(accountId);
  // MKT-212 — without an External provider nothing here may start a fetch.
  const hasExternalProvider = useAppStore(selectHasExternalProvider);
  const { isPending: isRefreshPending, refresh: refreshPrices } =
    useRefreshAccountPrices(accountId);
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
        {/* Summary header */}
        <div className="px-6 py-4 bg-m3-surface-container-high">
          {view.isLoading ? (
            <div className="h-4 w-32 bg-m3-surface-variant rounded animate-pulse" />
          ) : view.summary ? (
            <div className="flex items-center justify-between gap-4 flex-wrap">
              {/* flex-wrap — the stats + action buttons can overflow the window width
                  on narrow viewports/fonts; wrapping keeps every button clickable
                  instead of letting nowrap stats overlap them. */}
              <div className="flex items-center gap-4 min-w-0 flex-wrap">
                {/* Read-only "holdings as of a past date" selector. Leads the
                    header, label-less (named via aria-label, F24). Picking a past
                    date switches the page into the read-only as-of view; clearing
                    it (or picking today) returns to the live view. */}
                <div className="w-44 shrink-0">
                  <DateField
                    id="account-details-as-of-date"
                    aria-label={t("account_details.as_of_date_label")}
                    title={t("account_details.as_of_date_label")}
                    placeholder={t("account_details.as_of_today_placeholder")}
                    value={view.asOfDisplayDate}
                    onChange={(e) => view.setAsOfDate(e.target.value)}
                  />
                </div>
                {/* ACD-054 — performance-column period selector. The windowed
                    returns are a live-view metric, so the selector is hidden in
                    the read-only as-of view (the column pins to since-start). */}
                {!view.isAsOf && (
                  <div className="w-40 shrink-0">
                    <label htmlFor="account-details-perf-period" className="sr-only">
                      {t("account_details.perf_period_label")}
                    </label>
                    <select
                      id="account-details-perf-period"
                      className="w-full rounded-lg bg-m3-surface-container-high px-3 py-1.5 text-sm text-m3-on-surface"
                      value={view.perfPeriod}
                      aria-label={t("account_details.perf_period_label")}
                      title={t("account_details.perf_period_label")}
                      onChange={(event) =>
                        view.setPerfPeriod(event.target.value as StoredPerfPeriod)
                      }
                    >
                      {PERF_PERIODS.map((period) => (
                        <option key={period} value={period}>
                          {t(`account_details.perf_period_${period}`)}
                        </option>
                      ))}
                    </select>
                  </div>
                )}
                {/* CSH-094 / #864 — Global Value (cash + priced holdings, account currency), the
                    header's only total (the validated mock) */}
                <p className="text-sm text-m3-on-surface-variant whitespace-nowrap">
                  {t("account_details.total_global_value")}:{" "}
                  <span className="font-semibold text-m3-on-surface">
                    {view.summary.totalGlobalValue}
                  </span>
                </p>
                {/* MKT-208 — the account counts its outdated prices; nothing at zero */}
                {view.summary.outdatedPriceCount > 0 && (
                  <WarningChip
                    id="account-details-outdated-price-count"
                    label={t("mkt.outdated.count", { count: view.summary.outdatedPriceCount })}
                  />
                )}
              </div>
              {/* ACD-036 — header actions: big square icon buttons, name shown as tooltip */}
              <div className="flex items-center gap-2 flex-wrap">
                {/* PRF-010 — per-account "Performance" entry point (navigates via router path) */}
                <IconButton
                  id="account-details-performance"
                  shape="square"
                  size="lg"
                  variant="tonal"
                  icon={<TrendingUp size={20} />}
                  onClick={() =>
                    void navigate({
                      to: "/accounts/$accountId/performance",
                      params: { accountId },
                    })
                  }
                  aria-label={t("account_details.action_performance")}
                  title={t("account_details.action_performance")}
                />
                {/* TRX-036 — per-account overall transaction journal */}
                <IconButton
                  id="account-details-journal"
                  shape="square"
                  size="lg"
                  variant="tonal"
                  icon={<ScrollText size={20} />}
                  onClick={() =>
                    void navigate({
                      to: "/accounts/$accountId/journal",
                      params: { accountId },
                    })
                  }
                  aria-label={t("account_details.action_journal")}
                  title={t("account_details.action_journal")}
                />
                {/* MKT-131 — per-account "Refresh prices"; hidden in read-only as-of and
                    in a computer with no External provider chosen (MKT-212) */}
                {!view.readOnly && hasExternalProvider && (
                  <IconButton
                    id="account-details-refresh-prices"
                    shape="square"
                    size="lg"
                    variant="tonal"
                    icon={
                      <RefreshCw size={20} className={isRefreshPending ? "animate-spin" : ""} />
                    }
                    disabled={isRefreshPending}
                    onClick={() => void refreshPrices()}
                    aria-label={t("account_details.action_refresh_prices")}
                    title={t("account_details.action_refresh_prices")}
                  />
                )}
                {/* #864's mock — Record actions, big square buttons. Cash Deposit/Withdraw
                    are NOT here — they live on the always-present cash row (CSH-019).
                    Hidden in read-only as-of (#864's mock). */}
                {!view.readOnly && (
                  <>
                    {/* #864's mock — Open balance ("Add a position") */}
                    <IconButton
                      id="add-menu-open-balance"
                      shape="square"
                      size="lg"
                      variant="tonal"
                      icon={<PlusCircle size={20} />}
                      onClick={view.handleOpenBalanceOpen}
                      aria-label={t("account_details.action_open_balance")}
                      title={t("account_details.action_open_balance")}
                    />
                    {/* IMP — Import a file into this account */}
                    <IconButton
                      id="add-menu-import"
                      shape="square"
                      size="lg"
                      variant="tonal"
                      icon={<FileUp size={20} />}
                      onClick={view.handleImportOpen}
                      aria-label={t("account_details.action_import")}
                      title={t("account_details.action_import")}
                    />
                    {/* #864's mock — Record dividend */}
                    <IconButton
                      id="add-menu-dividend"
                      shape="square"
                      size="lg"
                      variant="tonal"
                      icon={<Coins size={20} />}
                      onClick={view.handleDividendOpen}
                      aria-label={t("account_details.action_record_dividend")}
                      title={t("account_details.action_record_dividend")}
                    />
                    {/* #864's mock — Record free shares */}
                    <IconButton
                      id="add-menu-free-shares"
                      shape="square"
                      size="lg"
                      variant="tonal"
                      icon={<Gift size={20} />}
                      onClick={view.handleFreeSharesOpen}
                      aria-label={t("account_details.action_record_free_shares")}
                      title={t("account_details.action_record_free_shares")}
                    />
                    {/* #864's mock — Record one-off management fee; hidden when the
                        account has the mechanism disabled (FEE-076) */}
                    {view.managementFeesEnabled && (
                      <IconButton
                        id="add-menu-management-fee"
                        shape="square"
                        size="lg"
                        variant="tonal"
                        icon={<Percent size={20} />}
                        onClick={view.handleManagementFeeOpen}
                        aria-label={t("account_details.action_record_management_fee")}
                        title={t("account_details.action_record_management_fee")}
                      />
                    )}
                    {/* #864's mock — Record interest; NOT gated by the management-fees
                        account parameter (INT-050) */}
                    <IconButton
                      id="add-menu-interest"
                      shape="square"
                      size="lg"
                      variant="tonal"
                      icon={<Sprout size={20} />}
                      onClick={view.handleInterestOpen}
                      aria-label={t("account_details.action_record_interest")}
                      title={t("account_details.action_record_interest")}
                    />
                  </>
                )}
              </div>
            </div>
          ) : null}
        </div>

        {/* Read-only as-of banner: shown while a past date is selected. */}
        {view.isAsOf && (
          <div
            id="account-details-as-of-banner"
            className="flex items-center justify-between gap-3 px-6 py-2 bg-m3-tertiary-container text-m3-on-tertiary-container text-sm"
          >
            <span>{t("account_details.as_of_banner", { date: view.asOfDateFormatted })}</span>
            <Button
              id="account-details-as-of-reset"
              variant="secondary"
              size="sm"
              icon={<RotateCcw size={14} />}
              onClick={() => view.setAsOfDate("")}
            >
              {t("account_details.as_of_back_to_today")}
            </Button>
          </div>
        )}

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
              <Button variant="secondary" size="sm" onClick={view.retry}>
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

      {/* SPL-061 — split modal for a specific holding (opened from its row action) */}
      {view.splitTarget && (
        <SplitModal
          isOpen
          onClose={view.handleSplitClose}
          accountId={accountId}
          target={view.splitTarget}
          accountCurrency={view.accountCurrency}
          onSubmitSuccess={view.handleSplitSuccess}
        />
      )}

      {/* FRA-010 — a fraction sold for cash, recorded on its own (opened from its row action) */}
      {view.fractionTarget && (
        <FractionModal
          isOpen
          onClose={view.handleFractionClose}
          accountId={accountId}
          target={view.fractionTarget}
          accountCurrency={view.accountCurrency}
          onSubmitSuccess={view.handleFractionSuccess}
        />
      )}

      {/* WOF-050 — write-off form for a specific holding (opened from its row action) */}
      {view.writeOffTarget && (
        <WriteOffModal
          isOpen
          onClose={view.handleWriteOffClose}
          accountId={accountId}
          target={view.writeOffTarget}
          onSubmitSuccess={view.handleWriteOffSuccess}
        />
      )}

      {/* TRF-050 — transfer form for a specific holding (opened from its row action) */}
      {view.transferTarget && (
        <TransferModal
          isOpen
          onClose={view.handleTransferClose}
          accountId={accountId}
          target={view.transferTarget}
          destinations={view.transferDestinations}
          onSubmitSuccess={view.handleTransferSuccess}
        />
      )}

      {/* #619 (window.md § cash-transfer-form) — cash transfer form, opened from the Cash row */}
      {view.cashTransferTarget && (
        <CashTransferModal
          isOpen
          onClose={view.handleCashTransferClose}
          accountId={accountId}
          target={view.cashTransferTarget}
          destinations={view.transferDestinations}
          onSubmitSuccess={view.handleCashTransferSuccess}
        />
      )}

      {/* #521 (window.md § share-exchange-form) — share exchange form for a specific holding */}
      {view.shareExchangeTarget && (
        <ShareExchangeModal
          isOpen
          onClose={view.handleShareExchangeClose}
          accountId={accountId}
          target={view.shareExchangeTarget}
          onSubmitSuccess={view.handleShareExchangeSuccess}
        />
      )}

      {/* #515 (the validated mock) — a holding's lots (opened from its row action) */}
      {view.lotsTarget && (
        <HoldingLotsModal
          isOpen
          onClose={view.handleLotsClose}
          accountId={accountId}
          target={view.lotsTarget}
        />
      )}

      {/* HNO-042 — holding-note modal for a specific holding (opened from its row action) */}
      {view.holdingNoteTarget && (
        <HoldingNoteModal
          isOpen
          onClose={view.handleHoldingNoteClose}
          accountId={accountId}
          target={view.holdingNoteTarget}
          onSubmitSuccess={view.handleHoldingNoteSuccess}
        />
      )}

      {/* FEE-011/030 — recurring fee-schedule modal for a specific holding */}
      {view.feeScheduleTarget && (
        <FeeScheduleModal
          isOpen
          onClose={view.handleFeeScheduleClose}
          accountId={accountId}
          assetId={view.feeScheduleTarget.assetId}
          assetName={view.feeScheduleTarget.assetName}
          onSubmitSuccess={view.handleFeeScheduleSuccess}
        />
      )}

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
