import {
  ArrowDownToLine,
  ArrowRightLeft,
  ArrowUpFromLine,
  ReceiptText,
  ScrollText,
} from "lucide-react";
import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { otherAccounts } from "@/lib/accountChoices";
import { isPositiveQuantity } from "@/lib/microUnits";
import { IconButton } from "@/ui/components/button/IconButton";
import { useCachedAccounts } from "../gateway";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import type { CashTransferTarget } from "../shared/types";

type CashRowActionsProps = {
  row: HoldingRowViewModel;
  accountId: string;
  /** Nothing is recorded here (an archived account, the demo): no action that records. */
  readOnly: boolean;
  /** Open the Deposit modal (CSH-091). */
  onDeposit?: () => void;
  /** Open the Withdrawal modal (CSH-091). */
  onWithdraw?: () => void;
  /** Open the Account Fee form (#1226's mock). */
  onAccountFee?: () => void;
  /** Open the cash transfer form (window.md § cash-transfer-form). */
  onTransferCash?: (target: CashTransferTarget) => void;
  onViewTransactions: () => void;
};

/** CSH-091 — what can be done with an account's cash, from its row. */
export function CashRowActions({
  row,
  accountId,
  readOnly,
  onDeposit,
  onWithdraw,
  onAccountFee,
  onTransferCash,
  onViewTransactions,
}: CashRowActionsProps) {
  const { t } = useTranslation();
  const accounts = useCachedAccounts();
  const sendingAccount = accounts.find((a) => a.id === accountId);
  const hasOtherAccount = otherAccounts(accounts, accountId).length > 0;
  const handleTransferCash = useCallback(() => {
    onTransferCash?.({
      heldCash: row.heldQuantity,
      accountName: sendingAccount?.name ?? "",
      accountCurrency: sendingAccount?.currency ?? "",
    });
  }, [onTransferCash, row.heldQuantity, sendingAccount]);

  return (
    <div className="grid grid-flow-col grid-rows-2 gap-1 justify-start">
      {/* Where nothing is recorded: Deposit/Withdraw are hidden (CSH-091). */}
      {!readOnly && (
        <>
          <IconButton
            icon={<ArrowDownToLine size={16} />}
            variant="success"
            size="sm"
            tooltip
            id={`action-record-deposit-${row.assetId}`}
            aria-label={t("cash.action_record_deposit")}
            onClick={onDeposit}
          />
          <IconButton
            icon={<ArrowUpFromLine size={16} />}
            variant="error"
            size="sm"
            tooltip
            id={`action-record-withdrawal-${row.assetId}`}
            aria-label={t("cash.action_record_withdrawal")}
            onClick={onWithdraw}
            disabled={!isPositiveQuantity(row.heldQuantity)}
          />
          <IconButton
            icon={<ReceiptText size={16} />}
            size="sm"
            tooltip
            id={`action-record-account-fee-${row.assetId}`}
            aria-label={t("account_fee.action_record")}
            onClick={onAccountFee}
            disabled={!isPositiveQuantity(row.heldQuantity)}
          />
          {/* The cash transfer, after the account fee, while another account exists and
              cash is held (window.md § cash-transfer-form). */}
          {onTransferCash && hasOtherAccount && isPositiveQuantity(row.heldQuantity) && (
            <IconButton
              icon={<ArrowRightLeft size={16} />}
              size="sm"
              tooltip
              id={`action-transfer-cash-${row.assetId}`}
              aria-label={t("cash_transfer.modal_title")}
              onClick={handleTransferCash}
            />
          )}
        </>
      )}
      {/* CSH-110 — view the cash transaction history (deposits/withdrawals) */}
      <IconButton
        icon={<ScrollText size={16} />}
        size="sm"
        tooltip
        id={`action-view-transactions-${row.assetId}`}
        aria-label={t("transaction.list_title")}
        onClick={onViewTransactions}
      />
    </div>
  );
}
