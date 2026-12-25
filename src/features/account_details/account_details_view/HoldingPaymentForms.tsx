import { DividendTransactionModal } from "../dividend_transaction/DividendTransactionModal";
import type { useAccountDetailsView } from "./useAccountDetailsView";

interface HoldingPaymentFormsProps {
  accountId: string;
  view: ReturnType<typeof useAccountDetailsView>;
}

/** The forms of what a holding pays, opened from the account's header. */
export function HoldingPaymentForms({ accountId, view }: HoldingPaymentFormsProps) {
  return (
    <>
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
    </>
  );
}
