import { useTranslation } from "react-i18next";
import { ConfirmationDialog } from "@/ui/components/modal/Dialog";
import { DeletedTransactionBox } from "./DeletedTransactionBox";
import type { TransactionRowViewModel } from "./presenter";
import { useDeleteTransactionDialog } from "./useDeleteTransactionDialog";

interface DeleteTransactionDialogProps {
  /** The line being deleted; none closes the dialog. */
  row: TransactionRowViewModel | undefined;
  /** Its account, when the row's own is not the one to send. */
  accountId: string;
  confirmId: string;
  onClose: () => void;
  /** After a deletion went through. */
  onDeleted: () => Promise<void> | void;
}

/**
 * TXL-040 / FRA-041 — the confirmation of a journal line's deletion, shared by both journals
 * (`useDeleteTransactionDialog`).
 */
export function DeleteTransactionDialog({
  row,
  accountId,
  confirmId,
  onClose,
  onDeleted,
}: DeleteTransactionDialogProps) {
  const { t } = useTranslation();
  const { busy, isOpen, subject, message, confirmLabel, onConfirm, secondary } =
    useDeleteTransactionDialog({ row, accountId, onClose, onDeleted });

  return (
    <ConfirmationDialog
      isOpen={isOpen}
      onCancel={onClose}
      onConfirm={onConfirm}
      title={t("transaction.delete_confirm_title")}
      above={subject && <DeletedTransactionBox id={`${confirmId}-subject`} shown={subject} />}
      message={message}
      confirmLabel={confirmLabel}
      cancelLabel={t("action.cancel")}
      variant="danger"
      confirmId={confirmId}
      secondary={secondary}
      busy={busy}
    />
  );
}
