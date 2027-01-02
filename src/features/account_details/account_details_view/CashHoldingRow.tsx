import { useTranslation } from "react-i18next";
import { isPositiveQuantity } from "@/lib/microUnits";
import { Button } from "@/ui/components/button/Button";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import {
  FIGURE_CELL,
  HOLDING_CELL,
  HOLDING_ROW,
  PINNED_ACTIONS_CELL,
  PINNED_ASSET_CELL,
} from "../shared/pinnedColumns";
import type { CashTransferTarget } from "../shared/types";
import { AssetLabel } from "./AssetLabel";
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
  const { t } = useTranslation();
  const offersEntry = !readOnly && !isPositiveQuantity(row.heldQuantity);
  const handleViewTransactions = useViewTransactions(accountId, row.assetId);
  return (
    <tr className={HOLDING_ROW}>
      {/* TODO-005 — actions first */}
      <td className={PINNED_ACTIONS_CELL}>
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
      <td className={PINNED_ASSET_CELL}>
        <AssetLabel name={row.assetName} reference={row.assetReference} />
      </td>
      {/* #1671 (the validated mock) — no cash yet: where it is entered */}
      {offersEntry ? (
        <td className={HOLDING_CELL} colSpan={4}>
          <Button id="action-enter-available-cash" variant="ghost" size="sm" onClick={onDeposit}>
            {t("cash.enter_available")}
          </Button>
        </td>
      ) : (
        <>
          <td className={HOLDING_CELL} />
          <td className={HOLDING_CELL} />
          <td className={HOLDING_CELL} />
          <td className={HOLDING_CELL} />
        </>
      )}
      {/* ACD-052B — the cash's value is its balance */}
      <td id={`holding-cash-balance-${row.assetId}`} className={FIGURE_CELL}>
        {row.quantity}
      </td>
      {/* ACD-052 — cash weight % of the account's Global Value */}
      <td id={`holding-weight-pct-${row.assetId}`} className={FIGURE_CELL}>
        {row.weightPct}
      </td>
      <td className={HOLDING_CELL} />
      <td className={HOLDING_CELL} />
      {/* DIV-072 — dividends / total-return columns are blank for the cash row */}
      <td className={HOLDING_CELL} />
      <td className={HOLDING_CELL} />
      {/* FEE-052 — management fees column is blank for the cash row (FEE-076: absent when disabled) */}
      {showManagementFees && <td className={HOLDING_CELL} />}
    </tr>
  );
}
