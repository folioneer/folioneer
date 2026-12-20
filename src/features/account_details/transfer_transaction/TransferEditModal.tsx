import { destinationsOfTransfer } from "@/lib/accountChoices";
import { isCashAsset } from "@/lib/cashAsset";
import { microToFieldDecimal, quantityToFieldDecimal } from "@/lib/microUnits";
import { useAppStore } from "@/lib/store";
import { CashTransferModal } from "../cash_transfer_transaction/CashTransferModal";
import { transferAveragePriceMicro } from "../shared/presenter";
import type { TransferTarget } from "../shared/types";
import { TransferModal } from "./TransferModal";
import { useTransferEdit } from "./useTransferEdit";

interface TransferEditModalProps {
  /** The transfer corrected as one (TRF-057). */
  transferId: string;
  onClose: () => void;
  onSubmitSuccess: () => void;
}

/**
 * TRF-057 — the transfer form for the whole transfer, opened from any of its parts in a
 * journal; a cash transfer opens the cash transfer form (TRF-074). Reads the transfer as one
 * (TRF-060) and what the sending account holds today; the average price shown is the
 * transfer out's own. A failed read shows its message and closes the form.
 */
export function TransferEditModal({
  transferId,
  onClose,
  onSubmitSuccess,
}: TransferEditModalProps) {
  const accounts = useAppStore((s) => s.accounts);
  const assets = useAppStore((s) => s.assets);
  const loaded = useTransferEdit(transferId, onClose);

  if (loaded === null) return null;

  const { transfer, heldQuantity } = loaded;
  const asset = assets.find((a) => a.id === transfer.asset_id);
  const from = accounts.find((a) => a.id === transfer.from_account_id);
  const destinations = destinationsOfTransfer(accounts, transfer);

  // TRF-074 — a cash transfer is corrected in its own form.
  if (isCashAsset(transfer.asset_id)) {
    return (
      <CashTransferModal
        isOpen
        onClose={onClose}
        accountId={transfer.from_account_id}
        target={{
          heldCash: heldQuantity,
          accountName: from?.name ?? "",
          accountCurrency: from?.currency ?? "",
        }}
        destinations={destinations}
        onSubmitSuccess={onSubmitSuccess}
        editMode={{
          transferId: transfer.transfer_id,
          toAccountId: transfer.to_account_id,
          initialDate: transfer.date,
          initialAmount: quantityToFieldDecimal(transfer.quantity_sent),
          initialRate: microToFieldDecimal(transfer.exchange_rate),
          initialNote: transfer.note ?? "",
        }}
      />
    );
  }

  const target: TransferTarget = {
    assetId: transfer.asset_id,
    assetName: asset?.name ?? "",
    assetReference: asset?.reference ?? "",
    heldQuantity,
    averagePriceMicro: transferAveragePriceMicro(transfer),
    accountName: from?.name ?? "",
    accountCurrency: from?.currency ?? "",
  };

  return (
    <TransferModal
      isOpen
      onClose={onClose}
      accountId={transfer.from_account_id}
      target={target}
      destinations={destinations}
      onSubmitSuccess={onSubmitSuccess}
      editMode={{
        transferId: transfer.transfer_id,
        toAccountId: transfer.to_account_id,
        initialDate: transfer.date,
        initialSent: quantityToFieldDecimal(transfer.quantity_sent),
        initialReceived: quantityToFieldDecimal(transfer.quantity_received),
        initialRate: microToFieldDecimal(transfer.exchange_rate),
        initialSentQuantity: transfer.quantity_sent,
        initialNote: transfer.note ?? "",
      }}
    />
  );
}
