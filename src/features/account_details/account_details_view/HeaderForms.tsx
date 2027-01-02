import { AccountImportModal } from "../account_import/AccountImportModal";
import { FreeSharesModal } from "../free_shares_transaction/FreeSharesModal";
import { InterestModal } from "../interest_transaction/InterestModal";
import { ManagementFeeModal } from "../management_fee_transaction/ManagementFeeModal";
import { OpenBalanceModal } from "../open_balance/OpenBalanceModal";
import type { useAccountDetailsView } from "./useAccountDetailsView";

interface HeaderFormsProps {
  accountId: string;
  view: ReturnType<typeof useAccountDetailsView>;
}

/** The forms the account's header opens, but what a holding pays. */
export function HeaderForms({ accountId, view }: HeaderFormsProps) {
  const forms = view.headerForms;
  return (
    <>
      {/* IMP — Mounted only while open: each opening starts from picking a file. */}
      {forms.importOpen && (
        <AccountImportModal
          onClose={forms.handleImportClose}
          accountId={accountId}
          accountName={view.summary?.accountName ?? ""}
          accountCurrency={view.accountCurrency}
        />
      )}

      {/* #864's mock — Open balance modal (account pre-filled, user picks asset inside) */}
      <OpenBalanceModal
        isOpen={forms.openBalanceOpen}
        onClose={forms.handleOpenBalanceClose}
        accountId={accountId}
        accountName={view.summary?.accountName ?? ""}
        assetId=""
        assetName=""
        onSubmitSuccess={forms.handleOpenBalanceSuccess}
      />

      {/* #864's mock, FSD-020 — Free-shares modal (distributing asset chosen inside) */}
      {forms.freeSharesOpen && (
        <FreeSharesModal
          isOpen
          onClose={forms.handleFreeSharesClose}
          accountId={accountId}
          heldAssets={view.activeNonCashHoldings}
          accountCurrency={view.accountCurrency}
          onSubmitSuccess={forms.handleFreeSharesSuccess}
        />
      )}

      {/* #864's mock, FEE-011 — one-off management-fee modal (charged asset chosen inside) */}
      {forms.managementFeeOpen && (
        <ManagementFeeModal
          isOpen
          onClose={forms.handleManagementFeeClose}
          accountId={accountId}
          heldAssets={view.activeNonCashHoldings}
          onSubmitSuccess={forms.handleManagementFeeSuccess}
        />
      )}

      {/* #864's mock, INT-020 — interest modal (credited asset chosen inside, cash line included) */}
      {forms.interestOpen && (
        <InterestModal
          isOpen
          onClose={forms.handleInterestClose}
          accountId={accountId}
          heldAssets={forms.interestEligibleHoldings}
          onSubmitSuccess={forms.handleInterestSuccess}
        />
      )}
    </>
  );
}
