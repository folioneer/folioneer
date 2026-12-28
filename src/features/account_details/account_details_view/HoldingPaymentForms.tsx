import { DividendTransactionModal } from "../dividend_transaction/DividendTransactionModal";
import { ReturnOfCapitalModal } from "../return_of_capital_transaction/ReturnOfCapitalModal";
import type { useAccountDetailsView } from "./useAccountDetailsView";

interface HoldingPaymentFormsProps {
  accountId: string;
  view: ReturnType<typeof useAccountDetailsView>;
}

/** The forms of what a holding pays, opened from the account's header or, for a dividend, from
 * the holding that pays it (DIV-013). */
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
          heldAssets={view.payingAssets}
          initialAssetId={view.dividendAssetId}
          onSubmitSuccess={view.handleDividendSuccess}
          onRecorded={view.handleDividendRecorded}
        />
      )}

      {/* #554's mock — Return of capital modal, mounted only while open as the dividend's */}
      {view.returnOfCapitalOpen && (
        <ReturnOfCapitalModal
          onClose={view.handleReturnOfCapitalClose}
          accountId={accountId}
          accountCurrency={view.accountCurrency}
          heldAssets={view.payingAssets}
          onSubmitSuccess={view.handleReturnOfCapitalSuccess}
          onRecorded={view.retry}
        />
      )}
    </>
  );
}
