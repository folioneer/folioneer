import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import { PINNED_ACTIONS_CELL, PINNED_ASSET_CELL } from "../shared/pinnedColumns";
import type { CashTransferTarget } from "../shared/types";
import { CashRowActions } from "./CashRowActions";
import { useViewTransactions } from "./useHoldingRowActions";

type CashHoldingRowProps = {
  row: HoldingRowViewModel;
  accountId: string;
  /** Open the Deposit modal (CSH-091). */
  onDeposit?: () => void;
  /** Open the Withdrawal modal (CSH-091). */
  onWithdraw?: () => void;
  /** Open the Account Fee form (#1226's mock). */
  onAccountFee?: () => void;
  /** Open the cash transfer form (window.md § cash-transfer-form). */
  onTransferCash?: (target: CashTransferTarget) => void;
  /** FEE-076 — render the Management Fees column; false when the account has the mechanism disabled. */
  showManagementFees: boolean;
  /** Nothing is recorded here (an archived account, the demo): no action that records. */
  readOnly: boolean;
};

/** CSH-091 — the account's cash row: no Buy/Sell/Inspect; Deposit, Withdraw and the cash transfer. */
export function CashHoldingRow({
  row,
  accountId,
  onDeposit,
  onWithdraw,
  onAccountFee,
  onTransferCash,
  showManagementFees,
  readOnly,
}: CashHoldingRowProps) {
  const handleViewTransactions = useViewTransactions(accountId, row.assetId);
  return (
    <tr className="group m3-tr">
      {/* TODO-005 — actions first, filling two rows */}
      <td className={`m3-td ${PINNED_ACTIONS_CELL}`}>
        <CashRowActions
          row={row}
          accountId={accountId}
          readOnly={readOnly}
          onDeposit={onDeposit}
          onWithdraw={onWithdraw}
          onAccountFee={onAccountFee}
          onTransferCash={onTransferCash}
          onViewTransactions={handleViewTransactions}
        />
      </td>
      <td className={`m3-td ${PINNED_ASSET_CELL}`}>
        <div className="flex flex-col">
          <span className="font-medium text-m3-on-surface">{row.assetName}</span>
          <span className="text-xs text-m3-on-surface-variant">{row.assetReference}</span>
        </div>
      </td>
      <td
        id={`holding-cash-balance-${row.assetId}`}
        className="m3-td text-right tabular-nums font-medium"
      >
        {row.quantity}
      </td>
      <td className="m3-td" />
      <td className="m3-td" />
      <td className="m3-td" />
      <td className="m3-td" />
      {/* ACD-052 — cash weight % of the account's Global Value */}
      <td id={`holding-weight-pct-${row.assetId}`} className="m3-td text-right tabular-nums">
        {row.weightPct}
      </td>
      <td className="m3-td" />
      <td className="m3-td" />
      {/* DIV-072 — dividends / total-return columns are blank for the cash row */}
      <td className="m3-td" />
      <td className="m3-td" />
      {/* FEE-052 — management fees column is blank for the cash row (FEE-076: absent when disabled) */}
      {showManagementFees && <td className="m3-td" />}
    </tr>
  );
}
