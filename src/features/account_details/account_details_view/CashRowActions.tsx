import { CircleArrowDown, CircleArrowUp, ScrollText } from "lucide-react";
import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { otherAccounts } from "@/lib/accountChoices";
import { isPositiveQuantity } from "@/lib/microUnits";
import { IconButton } from "@/ui/components/button/IconButton";
import { ActionMenu } from "@/ui/components/menu/ActionMenu";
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
  const holdsCash = isPositiveQuantity(row.heldQuantity);
  const handleTransferCash = useCallback(() => {
    onTransferCash?.({
      heldCash: row.heldQuantity,
      accountName: sendingAccount?.name ?? "",
      accountCurrency: sendingAccount?.currency ?? "",
    });
  }, [onTransferCash, row.heldQuantity, sendingAccount]);

  return (
    <div className="flex gap-0.5">
      {/* Where nothing is recorded: Deposit/Withdraw are hidden (CSH-091). */}
      {!readOnly && (
        <>
          <IconButton
            icon={<CircleArrowDown size={20} />}
            variant="gain"
            size="xs"
            shape="round"
            tooltip
            id={`action-record-deposit-${row.assetId}`}
            aria-label={t("cash.action_record_deposit")}
            onClick={onDeposit}
          />
          <IconButton
            icon={<CircleArrowUp size={20} />}
            variant="loss"
            size="xs"
            shape="round"
            tooltip
            id={`action-record-withdrawal-${row.assetId}`}
            aria-label={t("cash.action_record_withdrawal")}
            onClick={onWithdraw}
            disabled={!holdsCash}
          />
        </>
      )}
      {/* CSH-110 — view the cash transaction history (deposits/withdrawals) */}
      <IconButton
        icon={<ScrollText size={16} />}
        size="xs"
        shape="round"
        tooltip
        id={`action-view-transactions-${row.assetId}`}
        aria-label={t("transaction.list_title")}
        onClick={onViewTransactions}
      />
      {/* Both need cash: at zero, no list (CSH-091). */}
      {!readOnly && holdsCash && (
        <ActionMenu
          id={`action-more-${row.assetId}`}
          label={t("holding_menu.button")}
          items={[
            {
              id: `action-record-account-fee-${row.assetId}`,
              label: t("account_fee.action_record"),
              onSelect: () => onAccountFee?.(),
            },
            // The cash transfer, while another account exists
            // (window.md § cash-transfer-form).
            ...(onTransferCash && hasOtherAccount
              ? [
                  {
                    id: `action-transfer-cash-${row.assetId}`,
                    label: t("cash_transfer.modal_title"),
                    onSelect: handleTransferCash,
                  },
                ]
              : []),
          ]}
        />
      )}
    </div>
  );
}
