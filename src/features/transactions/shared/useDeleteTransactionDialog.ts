import { useCallback, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useAppStore } from "@/lib/store";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { formatIsoDateNumeric } from "@/ui/format/date";
import type { I18nMessage } from "@/ui/format/i18n";
import { useTransactions } from "../useTransactions";
import { deletedTransaction } from "./deletedTransactionPresenter";
import {
  deleteConfirmKey,
  operationDeleteMessage,
  type TransactionRowViewModel,
} from "./presenter";

interface UseDeleteTransactionDialogProps {
  row: TransactionRowViewModel | undefined;
  accountId: string;
  onClose: () => void;
  onDeleted: () => Promise<void> | void;
}

/**
 * TXL-040 / FRA-041 / FRA-052 — what the delete confirmation says and does: a line alone,
 * or a line of an operation of several lines deleted alone or with its whole operation; a
 * refusal says why (CSH-080). A second click while a deletion is on its way is ignored.
 */
export function useDeleteTransactionDialog({
  row,
  accountId,
  onClose,
  onDeleted,
}: UseDeleteTransactionDialogProps) {
  const { t, i18n } = useTranslation();
  const showSnackbar = useSnackbar();
  const { cancelTransaction, removeOperationGroup } = useTransactions();
  const rowAccount = row?.accountId || accountId;
  const currency = useAppStore(
    (state) => state.accounts.find((a) => a.id === rowAccount)?.currency,
  );
  const operation = row?.operation ?? null;
  const pending = useRef(false);
  const [busy, setBusy] = useState(false);

  const settle = useCallback(
    async (deleting: () => Promise<{ error: I18nMessage | null }>) => {
      if (pending.current) return;
      pending.current = true;
      setBusy(true);
      const { error } = await deleting().finally(() => {
        pending.current = false;
        setBusy(false);
      });
      onClose();
      if (error) {
        showSnackbar(t(error.key, error.vars), "error");
      } else {
        showSnackbar(t("transaction.success_deleted"), "success");
        await onDeleted();
      }
    },
    [onClose, onDeleted, showSnackbar, t],
  );

  const deleteLine = useCallback(() => {
    if (!row) return;
    void settle(() => cancelTransaction(row.id, rowAccount));
  }, [row, rowAccount, cancelTransaction, settle]);

  const deleteOperation = useCallback(() => {
    if (!row || !operation) return;
    void settle(() => removeOperationGroup(rowAccount, operation.groupId));
  }, [row, operation, rowAccount, removeOperationGroup, settle]);

  const named = operation
    ? operationDeleteMessage(operation, formatIsoDateNumeric(operation.date, i18n.language))
    : null;

  return {
    busy,
    isOpen: !!row,
    subject: row
      ? deletedTransaction(row, currency, formatIsoDateNumeric(row.date, i18n.language))
      : undefined,
    message: named
      ? t(named.key, { ...named.vars, operation: t(named.typeKey) })
      : t(deleteConfirmKey(row)),
    confirmLabel: t(operation ? "transaction.delete_the_operation" : "action.confirm"),
    onConfirm: operation ? deleteOperation : deleteLine,
    // SHX-040 — a part of a share exchange is removed with its whole exchange.
    secondary: operation
      ? {
          label: t(
            row?.type.startsWith("ShareExchange")
              ? "transaction.delete_the_exchange"
              : "transaction.delete_this_line",
          ),
          onClick: deleteLine,
        }
      : undefined,
  };
}
