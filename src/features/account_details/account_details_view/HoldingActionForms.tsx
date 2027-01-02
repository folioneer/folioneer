import { CashTransferModal } from "../cash_transfer_transaction/CashTransferModal";
import { FeeScheduleModal } from "../fee_schedule/FeeScheduleModal";
import { FractionModal } from "../fraction_transaction/FractionModal";
import { HoldingLotsModal } from "../holding_lots/HoldingLotsModal";
import { ShareExchangeModal } from "../share_exchange_transaction/ShareExchangeModal";
import { SplitModal } from "../split_transaction/SplitModal";
import { TransferModal } from "../transfer_transaction/TransferModal";
import { WriteOffModal } from "../write_off_transaction/WriteOffModal";
import type { useHoldingForms } from "./useHoldingForms";

interface HoldingActionFormsProps {
  accountId: string;
  accountCurrency: string;
  forms: ReturnType<typeof useHoldingForms>;
}

/** The forms a holding row's actions open, each mounted while the view holds its target. */
export function HoldingActionForms({ accountId, accountCurrency, forms }: HoldingActionFormsProps) {
  return (
    <>
      {/* SPL-061 — split modal for a specific holding (opened from its row action) */}
      {forms.splitTarget && (
        <SplitModal
          isOpen
          onClose={forms.handleSplitClose}
          accountId={accountId}
          target={forms.splitTarget}
          accountCurrency={accountCurrency}
          onSubmitSuccess={forms.handleSplitSuccess}
          onMarkRestored={forms.handleSplitMarkRestored}
        />
      )}

      {/* FRA-010 — a fraction sold for cash, recorded on its own (opened from its row action) */}
      {forms.fractionTarget && (
        <FractionModal
          isOpen
          onClose={forms.handleFractionClose}
          accountId={accountId}
          target={forms.fractionTarget}
          accountCurrency={accountCurrency}
          onSubmitSuccess={forms.handleFractionSuccess}
        />
      )}

      {/* WOF-050 — write-off form for a specific holding (opened from its row action) */}
      {forms.writeOffTarget && (
        <WriteOffModal
          isOpen
          onClose={forms.handleWriteOffClose}
          accountId={accountId}
          target={forms.writeOffTarget}
          onSubmitSuccess={forms.handleWriteOffSuccess}
        />
      )}

      {/* TRF-050 — transfer form for a specific holding (opened from its row action) */}
      {forms.transferTarget && (
        <TransferModal
          isOpen
          onClose={forms.handleTransferClose}
          accountId={accountId}
          target={forms.transferTarget}
          destinations={forms.transferDestinations}
          onSubmitSuccess={forms.handleTransferSuccess}
        />
      )}

      {/* #619 (window.md § cash-transfer-form) — cash transfer form, opened from the Cash row */}
      {forms.cashTransferTarget && (
        <CashTransferModal
          isOpen
          onClose={forms.handleCashTransferClose}
          accountId={accountId}
          target={forms.cashTransferTarget}
          destinations={forms.transferDestinations}
          onSubmitSuccess={forms.handleCashTransferSuccess}
        />
      )}

      {/* #521 (window.md § share-exchange-form) — share exchange form for a specific holding */}
      {forms.shareExchangeTarget && (
        <ShareExchangeModal
          isOpen
          onClose={forms.handleShareExchangeClose}
          accountId={accountId}
          target={forms.shareExchangeTarget}
          onSubmitSuccess={forms.handleShareExchangeSuccess}
        />
      )}

      {/* #515 (the validated mock) — a holding's lots (opened from its row action) */}
      {forms.lotsTarget && (
        <HoldingLotsModal
          isOpen
          onClose={forms.handleLotsClose}
          accountId={accountId}
          target={forms.lotsTarget}
        />
      )}

      {/* FEE-011/030 — recurring fee-schedule modal for a specific holding */}
      {forms.feeScheduleTarget && (
        <FeeScheduleModal
          isOpen
          onClose={forms.handleFeeScheduleClose}
          accountId={accountId}
          assetId={forms.feeScheduleTarget.assetId}
          assetName={forms.feeScheduleTarget.assetName}
          onSubmitSuccess={forms.handleFeeScheduleSuccess}
        />
      )}
    </>
  );
}
