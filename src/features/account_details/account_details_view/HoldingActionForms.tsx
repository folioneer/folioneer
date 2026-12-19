import { CashTransferModal } from "../cash_transfer_transaction/CashTransferModal";
import { FeeScheduleModal } from "../fee_schedule/FeeScheduleModal";
import { FractionModal } from "../fraction_transaction/FractionModal";
import { HoldingLotsModal } from "../holding_lots/HoldingLotsModal";
import { HoldingNoteModal } from "../holding_note/HoldingNoteModal";
import { ShareExchangeModal } from "../share_exchange_transaction/ShareExchangeModal";
import { SplitModal } from "../split_transaction/SplitModal";
import { TransferModal } from "../transfer_transaction/TransferModal";
import { WriteOffModal } from "../write_off_transaction/WriteOffModal";
import type { useAccountDetailsView } from "./useAccountDetailsView";

interface HoldingActionFormsProps {
  accountId: string;
  view: ReturnType<typeof useAccountDetailsView>;
}

/** The forms a holding row's actions open, each mounted while the view holds its target. */
export function HoldingActionForms({ accountId, view }: HoldingActionFormsProps) {
  return (
    <>
      {/* SPL-061 — split modal for a specific holding (opened from its row action) */}
      {view.splitTarget && (
        <SplitModal
          isOpen
          onClose={view.handleSplitClose}
          accountId={accountId}
          target={view.splitTarget}
          accountCurrency={view.accountCurrency}
          onSubmitSuccess={view.handleSplitSuccess}
          onMarkRestored={view.handleSplitMarkRestored}
        />
      )}

      {/* FRA-010 — a fraction sold for cash, recorded on its own (opened from its row action) */}
      {view.fractionTarget && (
        <FractionModal
          isOpen
          onClose={view.handleFractionClose}
          accountId={accountId}
          target={view.fractionTarget}
          accountCurrency={view.accountCurrency}
          onSubmitSuccess={view.handleFractionSuccess}
        />
      )}

      {/* WOF-050 — write-off form for a specific holding (opened from its row action) */}
      {view.writeOffTarget && (
        <WriteOffModal
          isOpen
          onClose={view.handleWriteOffClose}
          accountId={accountId}
          target={view.writeOffTarget}
          onSubmitSuccess={view.handleWriteOffSuccess}
        />
      )}

      {/* TRF-050 — transfer form for a specific holding (opened from its row action) */}
      {view.transferTarget && (
        <TransferModal
          isOpen
          onClose={view.handleTransferClose}
          accountId={accountId}
          target={view.transferTarget}
          destinations={view.transferDestinations}
          onSubmitSuccess={view.handleTransferSuccess}
        />
      )}

      {/* #619 (window.md § cash-transfer-form) — cash transfer form, opened from the Cash row */}
      {view.cashTransferTarget && (
        <CashTransferModal
          isOpen
          onClose={view.handleCashTransferClose}
          accountId={accountId}
          target={view.cashTransferTarget}
          destinations={view.transferDestinations}
          onSubmitSuccess={view.handleCashTransferSuccess}
        />
      )}

      {/* #521 (window.md § share-exchange-form) — share exchange form for a specific holding */}
      {view.shareExchangeTarget && (
        <ShareExchangeModal
          isOpen
          onClose={view.handleShareExchangeClose}
          accountId={accountId}
          target={view.shareExchangeTarget}
          onSubmitSuccess={view.handleShareExchangeSuccess}
        />
      )}

      {/* #515 (the validated mock) — a holding's lots (opened from its row action) */}
      {view.lotsTarget && (
        <HoldingLotsModal
          isOpen
          onClose={view.handleLotsClose}
          accountId={accountId}
          target={view.lotsTarget}
        />
      )}

      {/* HNO-042 — holding-note modal for a specific holding (opened from its row action) */}
      {view.holdingNoteTarget && (
        <HoldingNoteModal
          isOpen
          onClose={view.handleHoldingNoteClose}
          accountId={accountId}
          target={view.holdingNoteTarget}
          onSubmitSuccess={view.handleHoldingNoteSuccess}
        />
      )}

      {/* FEE-011/030 — recurring fee-schedule modal for a specific holding */}
      {view.feeScheduleTarget && (
        <FeeScheduleModal
          isOpen
          onClose={view.handleFeeScheduleClose}
          accountId={accountId}
          assetId={view.feeScheduleTarget.assetId}
          assetName={view.feeScheduleTarget.assetName}
          onSubmitSuccess={view.handleFeeScheduleSuccess}
        />
      )}
    </>
  );
}
