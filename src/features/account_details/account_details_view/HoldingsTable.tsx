import { useTranslation } from "react-i18next";
import { FIGURE_HEADER, PINNED_ACTIONS_HEADER, PINNED_ASSET_HEADER } from "../shared/pinnedColumns";
import { HoldingRow } from "./HoldingRow";
import type { useAccountDetailsView } from "./useAccountDetailsView";

interface HoldingsTableProps {
  accountId: string;
  view: ReturnType<typeof useAccountDetailsView>;
}

/** CSH-095 — the active holdings; the Cash row is always there, even at zero, so the table is. */
export function HoldingsTable({ accountId, view }: HoldingsTableProps) {
  const { t } = useTranslation();
  const forms = view.holdingForms;
  return (
    <div className="w-max min-w-full bg-m3-surface-container-low">
      <table id="holdings-table" className="w-full border-collapse">
        <thead className="sticky top-0 bg-m3-surface-container z-20">
          <tr>
            <th className={PINNED_ACTIONS_HEADER}>{t("transaction.column_actions")}</th>
            <th className={PINNED_ASSET_HEADER}>{t("account_details.column_asset")}</th>
            <th className={FIGURE_HEADER}>{t("account_details.column_quantity")}</th>
            <th className={FIGURE_HEADER}>{t("account_details.column_avg_price")}</th>
            {/* SEL-042 — Realized P&L column */}
            <th className={FIGURE_HEADER}>{t("account_details.column_realized_pnl")}</th>
            {/* MKT-030 — Current price column */}
            <th className={FIGURE_HEADER}>{t("account_details.column_current_price")}</th>
            {/* MKT-143 — Current value column */}
            <th className={FIGURE_HEADER}>{t("account_details.column_current_value")}</th>
            {/* ACD-052 — Weight % column */}
            <th className={FIGURE_HEADER}>{t("account_details.column_weight_pct")}</th>
            {/* MKT-032/034 — Unrealized P&L column */}
            <th className={FIGURE_HEADER}>{t("account_details.column_unrealized_pnl")}</th>
            {/* MKT-035 / ACD-059 — Performance % column, since the start */}
            <th className={FIGURE_HEADER}>{t("account_details.column_performance_pct")}</th>
            {/* DIV-072 — Dividends received column */}
            <th className={FIGURE_HEADER}>{t("account_details.column_dividends_received")}</th>
            {/* DIV-072 — Total return % column */}
            <th className={FIGURE_HEADER}>{t("account_details.column_total_return_pct")}</th>
            {/* FEE-052 — Management fees deducted column; hidden when the
                          account has the mechanism disabled (FEE-076) */}
            {view.managementFeesEnabled && (
              <th className={FIGURE_HEADER}>{t("account_details.column_management_fees")}</th>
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
              onWriteOff={forms.handleWriteOffOpen}
              onTransfer={forms.handleTransferOpen}
              onTransferCash={forms.handleCashTransferOpen}
              onShareExchange={forms.handleShareExchangeOpen}
              onPriceHistory={view.handlePriceHistory}
              onDeposit={view.handleDepositOpen}
              onWithdraw={view.handleWithdrawalOpen}
              onAccountFee={view.handleAccountFeeOpen}
              onDividend={view.handleDividendOpenFor}
              onManageFee={view.managementFeesEnabled ? forms.handleFeeScheduleOpen : undefined}
              onSplit={forms.handleSplitOpen}
              onSplitMark={forms.handleSplitMark}
              onFraction={forms.handleFractionOpen}
              onLots={forms.showsLots ? forms.handleLotsOpen : undefined}
              showManagementFees={view.managementFeesEnabled}
              readOnly={view.readOnly}
            />
          ))}
        </tbody>
      </table>
    </div>
  );
}
