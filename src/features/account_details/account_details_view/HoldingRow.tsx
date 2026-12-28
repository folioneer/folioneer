import { Bell, BellRing } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { StoredPerfPeriod } from "@/lib/perfPeriodStorage";
import { LinkButton } from "@/ui/components/button/LinkButton";
import { useCachedAssets } from "../gateway";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import { PnlCell } from "../shared/PnlCell";
import { PINNED_ACTIONS_CELL, PINNED_ASSET_CELL } from "../shared/pinnedColumns";
import { hasNoPeriodFigure, selectPerformanceCell } from "../shared/presenter";
import type { CashTransferTarget } from "../shared/types";
import { CashHoldingRow } from "./CashHoldingRow";
import { HoldingPriceCell } from "./HoldingPriceCell";
import { HoldingRowActions } from "./HoldingRowActions";
import { UnrecordedSplitWarnings } from "./UnrecordedSplitWarnings";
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
  /** MKT-190 — true while this holding's backfill runs. */
  isBackfillingPriceHistory?: boolean;
  /** MKT-235 — marks an unrecorded split of the holding as handled in the account. */
  onSplitMark?: (assetId: string, date: string) => void;
  /** FEE-076 — render the Management Fees column; false when the account has the mechanism disabled. */
  showManagementFees?: boolean;
  /** ACD-054 — selected period for the Performance % column. */
  perfPeriod?: StoredPerfPeriod;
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
  isBackfillingPriceHistory = false,
  onSplitMark,
  showManagementFees = true,
  perfPeriod = "since_start",
  readOnly = false,
  ...handlers
}: HoldingRowProps) {
  const { t } = useTranslation();
  const asset = useCachedAssets().find((a) => a.id === row.assetId);
  const isArchived = asset?.is_archived ?? false;
  const isPriceRefreshBlocked = asset?.price_refresh_blocked ?? false;
  const { handleOpenAssetDetail, handleRowKeyDown } = useOpenAssetDetail(row.assetId, isArchived);
  const handleRecordFxRate = useRecordFxRate(accountId, row.assetCurrency);
  const { onSplit } = handlers;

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

  // ACD-054 — the Performance % cell for the selected period; since-start keeps
  // the existing figure, the windowed periods read their Simple Dietz return.
  const performanceCell = selectPerformanceCell(row, perfPeriod);

  return (
    <tr
      className="group m3-tr"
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
      {/* TODO-005 — actions first, filling two rows */}
      <td className={`m3-td ${PINNED_ACTIONS_CELL}`}>
        <HoldingRowActions
          row={row}
          accountId={accountId}
          isBackfillingPriceHistory={isBackfillingPriceHistory}
          readOnly={readOnly}
          {...handlers}
        />
      </td>
      <td className={`m3-td ${PINNED_ASSET_CELL}`}>
        <div className="flex flex-col">
          <span className="font-medium text-m3-on-surface">{row.assetName}</span>
          <span className="text-xs text-m3-on-surface-variant">{row.assetReference}</span>
          <UnrecordedSplitWarnings
            assetId={row.assetId}
            splits={row.unrecordedSplits}
            onRecord={!readOnly && !isArchived ? onSplit : undefined}
            onMark={!readOnly && !isArchived ? onSplitMark : undefined}
          />
          {/* HNO-041 — pinned note: optional bell (armed / triggered) + single
              truncated line, full text as tooltip */}
          {row.noteText !== null && (
            <span
              id={`holding-note-${row.assetId}`}
              title={row.noteText}
              className="flex items-center gap-1 max-w-56 text-xs text-m3-on-surface-variant"
            >
              {row.noteHasAlarm &&
                (row.noteAlarmTriggered ? (
                  <BellRing
                    id={`holding-note-bell-${row.assetId}`}
                    size={12}
                    className="shrink-0 text-m3-error fill-current"
                    role="img"
                    aria-label={t("holding_note.bell_triggered")}
                  />
                ) : (
                  <Bell
                    id={`holding-note-bell-${row.assetId}`}
                    size={12}
                    className="shrink-0 text-m3-on-surface-variant"
                    role="img"
                    aria-label={t("holding_note.bell_armed")}
                  />
                ))}
              <span className="truncate">{row.noteText}</span>
            </span>
          )}
        </div>
      </td>
      <td id={`holding-quantity-${row.assetId}`} className="m3-td text-right tabular-nums">
        {row.quantity}
      </td>
      <td id={`holding-avg-price-${row.assetId}`} className="m3-td text-right tabular-nums">
        {row.averagePrice}
      </td>
      {/* SEL-042 — Realized P&L */}
      <td className="m3-td text-right">
        <PnlCell value={row.realizedPnl} raw={row.realizedPnlRaw} />
        {/* WOF-059 — the lost part of the realized P&L, when there is one */}
        {row.realizedLost !== null && (
          <div
            id={`holding-realized-lost-${row.assetId}`}
            className="text-xs text-m3-on-surface-variant"
          >
            {t("account_details.realized_lost", { amount: row.realizedLost })}
          </div>
        )}
      </td>
      <HoldingPriceCell
        row={row}
        isPriceRefreshBlocked={isPriceRefreshBlocked}
        readOnly={readOnly}
      />
      {/* MKT-143 — Current value = current price × quantity (asset currency) */}
      <td id={`holding-current-value-${row.assetId}`} className="m3-td text-right tabular-nums">
        {row.currentValue}
      </td>
      {/* ACD-052 — Weight % of the account's Global Value */}
      <td id={`holding-weight-pct-${row.assetId}`} className="m3-td text-right tabular-nums">
        {row.weightPct}
      </td>
      {/* MKT-032/034 — Unrealized P&L; FXR-012 — foreign-currency holdings with a
          price but no usable rate show a Record-FX-rate shortcut instead of "—" */}
      <td className="m3-td text-right">
        {row.unrealizedPnl !== "—" ? (
          <div className="flex flex-col items-end gap-0.5">
            <PnlCell value={row.unrealizedPnl} raw={row.unrealizedPnlRaw ?? 0} />
            {row.fxStaleness && (
              <span className="text-[10px] text-m3-on-surface-variant">
                {t(row.fxStaleness.key, row.fxStaleness.params)}
              </span>
            )}
          </div>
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
      {/* MKT-035 / ACD-054 — Performance % over the selected period; ACD-057 — a window
          with no figure says why on hover */}
      <td
        id={`holding-period-performance-${row.assetId}`}
        title={
          hasNoPeriodFigure(row, perfPeriod) ? t("account_details.perf_period_none") : undefined
        }
        className="m3-td text-right tabular-nums"
      >
        {performanceCell.formatted !== "—" ? (
          <span
            className={
              performanceCell.raw !== null && performanceCell.raw < 0
                ? "text-m3-loss"
                : "text-m3-gain"
            }
          >
            {performanceCell.formatted}
          </span>
        ) : (
          <span className="text-m3-on-surface-variant">{performanceCell.formatted}</span>
        )}
      </td>
      {/* DIV-072 — Dividends received (always shown) */}
      <td
        id={`holding-dividends-received-${row.assetId}`}
        className="m3-td text-right tabular-nums"
      >
        {row.dividendsReceived}
      </td>
      {/* DIV-072 — Total return % (price + dividends); "—" when not computable */}
      <td className="m3-td text-right tabular-nums">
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
        <td id={`holding-management-fees-${row.assetId}`} className="m3-td text-right tabular-nums">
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
