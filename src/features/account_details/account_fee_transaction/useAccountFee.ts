import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Transaction } from "@/bindings";
import { getLastAccountFeeNote, setLastAccountFeeNote } from "@/lib/lastAccountFeeNoteStorage";
import { getLastOperationDate, setLastOperationDate } from "@/lib/lastOperationDateStorage";
import { logger } from "@/lib/logger";
import { decimalToMicro, microToExactDecimal, microToFieldDecimal } from "@/lib/microUnits";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { I18nMessage } from "@/ui/format/i18n";
import { accountDetailsGateway } from "../gateway";
import { validateAmount, validateDate } from "../shared/validateCashForm";
import { accountFeeGateway } from "./gateway";
import { accountFeeErrorToI18n } from "./presenter";

interface UseAccountFeeProps {
  accountId: string;
  /** When present, the modal edits this existing Account Fee via correct_transaction (AFE-030). */
  editTransaction?: Transaction | null;
  onSubmitSuccess?: () => void;
}

interface AccountFeeFormData {
  date: string;
  amount: string;
  note: string;
}

const UNKNOWN_ERROR: I18nMessage = { key: "error.Unknown" };

export function useAccountFee({ accountId, editTransaction, onSubmitSuccess }: UseAccountFeeProps) {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();
  const isEdit = editTransaction != null;

  const [formData, setFormData] = useState<AccountFeeFormData>(() =>
    editTransaction
      ? {
          date: editTransaction.date,
          amount: microToFieldDecimal(editTransaction.total_amount),
          note: editTransaction.note ?? "",
        }
      : {
          date: getLastOperationDate(accountId),
          amount: "",
          note: getLastAccountFeeNote(accountId),
        },
  );
  const [error, setError] = useState<I18nMessage | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);

  const isFormValid = useMemo(
    () => validateAmount(formData.amount) === null && validateDate(formData.date) === null,
    [formData.amount, formData.date],
  );

  const handleChange = useCallback((field: keyof AccountFeeFormData, value: string) => {
    setFormData((prev) => ({ ...prev, [field]: value }));
  }, []);

  const handleSubmit = useCallback(
    async (e: React.FormEvent) => {
      e.preventDefault();
      const amountErr = validateAmount(formData.amount);
      const dateErr = validateDate(formData.date);
      const validationError = amountErr ?? dateErr;
      if (validationError) {
        setError(validationError);
        return;
      }

      setError(null);
      setIsSubmitting(true);
      try {
        const amountMicros = decimalToMicro(formData.amount);
        // AFE-030 — edit reuses correct_transaction; create uses record_account_fee.
        const result = editTransaction
          ? await accountDetailsGateway.correctTransaction(editTransaction.id, accountId, {
              date: formData.date,
              quantity: microToExactDecimal(amountMicros),
              unit_price: editTransaction.unit_price,
              exchange_rate: editTransaction.exchange_rate,
              fees: editTransaction.fees,
              total_amount: null,
              note: formData.note || null,
            })
          : await accountFeeGateway.recordAccountFee({
              account_id: accountId,
              date: formData.date,
              amount_micros: amountMicros,
              note: formData.note || null,
            });
        if (result.status === "error") {
          logger.error("[useAccountFee] submit failed", {
            error: result.error,
          });
          setError(accountFeeErrorToI18n(result.error));
          return;
        }
        if (!isEdit) {
          setLastOperationDate(accountId, formData.date);
          setLastAccountFeeNote(accountId, formData.note);
        }
        showSnackbar(t(isEdit ? "account_fee.updated" : "account_fee.recorded"), "success");
        onSubmitSuccess?.();
      } catch (e) {
        logger.error("Failed to save account fee", { error: e });
        setError(UNKNOWN_ERROR);
      } finally {
        setIsSubmitting(false);
      }
    },
    [accountId, editTransaction, isEdit, formData, t, showSnackbar, onSubmitSuccess],
  );

  return {
    formData,
    error,
    isSubmitting,
    isFormValid,
    handleChange,
    handleSubmit,
  };
}
