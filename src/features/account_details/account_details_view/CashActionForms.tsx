import { AccountFeeModal } from "../account_fee_transaction/AccountFeeModal";
import { DepositTransactionModal } from "../deposit_transaction/DepositTransactionModal";
import { WithdrawalTransactionModal } from "../withdrawal_transaction/WithdrawalTransactionModal";
import type { useAccountDetailsView } from "./useAccountDetailsView";

interface CashActionFormsProps {
  accountId: string;
  view: ReturnType<typeof useAccountDetailsView>;
}

/** The forms the cash row's actions open. */
export function CashActionForms({ accountId, view }: CashActionFormsProps) {
  return (
    <>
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

      {/* #1226's mock — Account Fee modal. Mounted only while open (see deposit note). */}
      {view.accountFeeOpen && (
        <AccountFeeModal
          isOpen
          onClose={view.handleAccountFeeClose}
          accountId={accountId}
          accountName={view.summary?.accountName ?? ""}
          accountCurrency={view.accountCurrency}
          onSubmitSuccess={view.handleAccountFeeSuccess}
        />
      )}
    </>
  );
}
