import { useTranslation } from "react-i18next";
import { LinkButton } from "@/ui/components/button/LinkButton";
import { HoverDetail } from "@/ui/components/hover/HoverDetail";
import { FigureCurrency } from "@/ui/components/quantity/FigureCurrency";
import { Quantity } from "@/ui/components/quantity/Quantity";
import { useCachedAccounts } from "../gateway";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import { PnlCell } from "../shared/PnlCell";
import {
  FIGURE_CELL,
  HOLDING_ROW,
  PINNED_ACTIONS_CELL,
  PINNED_ASSET_CELL,
} from "../shared/pinnedColumns";
import { DASH } from "../shared/presenter";
import type { CashTransferTarget } from "../shared/types";
import { AssetLabel } from "./AssetLabel";
import { CashHoldingRow } from "./CashHoldingRow";
import { HoldingPriceCell } from "./HoldingPriceCell";
import { HoldingRowActions } from "./HoldingRowActions";
import { UnrecordedSplitChip } from "./UnrecordedSplitChip";
import { useAssetFlags } from "./useAssetFlags";
import {
  type HoldingRowActionHandlers,
  useOpenAssetDetail,
  useRecordFxRate,
} from "./useHoldingRowActions";

type HoldingRowProps = HoldingRowActionHandlers & {
  row: HoldingRowViewModel;
  accountId: string;
  /** Cash variant — open the cash transfer form (window.md § cash-transfer-form). */
  onTransferCash?: (target: CashTransferTarget) => void;
  /** Cash variant — open Deposit modal (CSH-091). */
  onDeposit?: () => void;
  /** Cash variant — open Withdrawal modal (CSH-091). */
  onWithdraw?: () => void;
  /** Cash variant — open the Account Fee form (#1226's mock). */
  onAccountFee?: () => void;
  /** FEE-076 — render the Management Fees column; false when the account has the mechanism disabled. */
  showManagementFees?: boolean;
  /** Nothing is recorded here (an archived account, the demo): no action that records. */
  readOnly?: boolean;
};

export function HoldingRow({
  row,
  accountId,
  onTransferCash,
  onDeposit,
  onWithdraw,
  onAccountFee,
  showManagementFees = true,
  readOnly = false,
  ...handlers
}: HoldingRowProps) {
  const { t } = useTranslation();
  const { isArchived, isPriceRefreshBlocked } = useAssetFlags(row.assetId);
  const accountCurrency = useCachedAccounts().find((a) => a.id === accountId)?.currency;
  // The price and the value are in the asset's currency, every other figure in the account's.
  const foreignCurrency =
    accountCurrency !== undefined && accountCurrency !== row.assetCurrency
      ? row.assetCurrency
      : null;
  const { handleOpenAssetDetail, handleRowKeyDown } = useOpenAssetDetail(row.assetId, isArchived);
  const handleRecordFxRate = useRecordFxRate(accountId, row.assetCurrency);

  if (row.isCash) {
    return (
      <CashHoldingRow
        row={row}
        accountId={accountId}
        onDeposit={onDeposit}
        onWithdraw={onWithdraw}
        onAccountFee={onAccountFee}
        onTransferCash={onTransferCash}
        showManagementFees={showManagementFees}
        readOnly={readOnly}
      />
    );
  }

  return (
    <tr
      className={HOLDING_ROW}
      id={`holding-row-${row.assetId}`}
      // Archived rows can't be edited (handleOpenAssetDetail no-ops), so they stay
      // out of the tab order rather than becoming an unlabeled keyboard dead-end.
      tabIndex={readOnly || isArchived ? undefined : 0}
      aria-label={
        readOnly || isArchived
          ? undefined
          : t("account_details.open_edit_asset", { name: row.assetName })
      }
      onDoubleClick={readOnly ? undefined : handleOpenAssetDetail}
      onKeyDown={readOnly ? undefined : handleRowKeyDown}
    >
      {/* TODO-005 — actions first */}
      <td className={PINNED_ACTIONS_CELL}>
        <HoldingRowActions
          row={row}
          accountId={accountId}
          handlers={handlers}
          readOnly={readOnly}
        />
      </td>
      <td className={PINNED_ASSET_CELL}>
        <AssetLabel name={row.assetName} reference={row.assetReference}>
          <UnrecordedSplitChip assetId={row.assetId} splits={row.unrecordedSplits} />
        </AssetLabel>
      </td>
      <td id={`holding-quantity-${row.assetId}`} className={FIGURE_CELL}>
        <Quantity shown={row.quantity} exact={row.exactQuantity} />
      </td>
      <td id={`holding-avg-price-${row.assetId}`} className={FIGURE_CELL}>
        {row.averagePrice}
      </td>
      {/* SEL-042 — Realized P&L */}
      <td className={FIGURE_CELL}>
        {/* WOF-059 — the lost part of the realized P&L, when there is one, read on hover */}
        <HoverDetail
          id={`holding-realized-lost-${row.assetId}`}
          detail={
            row.realizedLost !== null &&
            t("account_details.realized_lost", { amount: row.realizedLost })
          }
        >
          <PnlCell value={row.realizedPnl} raw={row.realizedPnlRaw} />
        </HoverDetail>
      </td>
      <HoldingPriceCell
        row={row}
        foreignCurrency={foreignCurrency}
        isPriceRefreshBlocked={isPriceRefreshBlocked}
        readOnly={readOnly}
      />
      {/* MKT-143 — Current value = current price × quantity (asset currency) */}
      <td id={`holding-current-value-${row.assetId}`} className={FIGURE_CELL}>
        {row.currentValue !== DASH && row.currentPrice.kind !== "present" ? (
          /* PRF-022A — no price: the value is the cost */
          <span className="text-m3-on-surface-variant">
            {row.currentValue} <span className="text-xs">{t("account_details.at_cost")}</span>
          </span>
        ) : (
          row.currentValue
        )}
        {row.currentValue !== DASH && <FigureCurrency currency={foreignCurrency} />}
      </td>
      {/* ACD-052 — Weight % of the account's Global Value */}
      <td id={`holding-weight-pct-${row.assetId}`} className={FIGURE_CELL}>
        {row.weightPct}
      </td>
      {/* MKT-032/034 — Unrealized P&L; FXR-012 — foreign-currency holdings with a
          price but no usable rate show a Record-FX-rate shortcut instead of "—" */}
      <td className={FIGURE_CELL}>
        {row.unrealizedPnl !== "—" ? (
          <HoverDetail
            id={`holding-fx-staleness-${row.assetId}`}
            detail={row.fxStaleness && t(row.fxStaleness.key, row.fxStaleness.params)}
          >
            <PnlCell value={row.unrealizedPnl} raw={row.unrealizedPnlRaw ?? 0} />
          </HoverDetail>
        ) : row.currentPrice.kind === "present" && !readOnly ? (
          /* Where nothing is recorded: the Record-FX-rate shortcut (a write) is
             hidden. */
          <LinkButton
            id={`action-record-fx-rate-${row.assetId}`}
            onClick={handleRecordFxRate}
            className="text-sm"
          >
            {t("currency.action_record_fx_rate")}
          </LinkButton>
        ) : (
          <span className="text-m3-on-surface-variant">{row.unrealizedPnl}</span>
        )}
      </td>
      {/* MKT-035 / ACD-059 — Performance % since the start */}
      <td id={`holding-performance-${row.assetId}`} className={FIGURE_CELL}>
        {row.performancePct !== "—" ? (
          <span
            className={
              row.unrealizedPnlRaw !== null && row.unrealizedPnlRaw < 0
                ? "text-m3-loss"
                : "text-m3-gain"
            }
          >
            {row.performancePct}
          </span>
        ) : (
          <span className="text-m3-on-surface-variant">{row.performancePct}</span>
        )}
      </td>
      {/* DIV-072 — Dividends received (always shown) */}
      <td id={`holding-dividends-received-${row.assetId}`} className={FIGURE_CELL}>
        {row.dividendsReceived}
      </td>
      {/* DIV-072 — Total return % (price + dividends); "—" when not computable */}
      <td className={FIGURE_CELL}>
        {row.totalReturnPct !== "—" ? (
          <span
            className={
              row.totalReturnPctRaw !== null && row.totalReturnPctRaw < 0
                ? "text-m3-loss"
                : "text-m3-gain"
            }
          >
            {row.totalReturnPct}
          </span>
        ) : (
          <span className="text-m3-on-surface-variant">{row.totalReturnPct}</span>
        )}
      </td>
      {/* FEE-052 — Management fees deducted; FEE-074 — the active schedule's annual
          rate rides along when one exists; FEE-076 — column absent when the account
          has the mechanism disabled */}
      {showManagementFees && (
        <td id={`holding-management-fees-${row.assetId}`} className={FIGURE_CELL}>
          {row.feeRatePct !== null ? (
            <>
              {row.managementFees}{" "}
              <span
                id={`holding-fee-rate-${row.assetId}`}
                className="text-m3-on-surface-variant text-xs"
              >
                · {row.feeRatePct}
              </span>
            </>
          ) : (
            row.managementFees
          )}
        </td>
      )}
    </tr>
  );
}
