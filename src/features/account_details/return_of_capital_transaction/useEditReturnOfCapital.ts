import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TransactionDraft } from "@/bindings";
import { logger } from "@/lib/logger";
import {
  decimalToMicro,
  decimalToQuantity,
  MONEY_DECIMALS,
  microToFormatted,
} from "@/lib/microUnits";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { I18nMessage } from "@/ui/format/i18n";
import { type DraftFieldOverrides, useDraftProblemDisplay } from "../shared/useDraftProblemDisplay";
import { useTransactionDraftCheck } from "../shared/useTransactionDraftCheck";
import { returnOfCapitalGateway } from "./gateway";
import { type EditedReturnOfCapital, returnOfCapitalErrorToI18n } from "./presenter";

interface UseEditReturnOfCapitalProps {
  returnOfCapital: EditedReturnOfCapital;
  /** Called once the correction is recorded (the caller closes and refreshes). */
  onSubmitSuccess: () => void;
}

interface EditReturnOfCapitalFormData {
  date: string;
  amount: string;
  exchangeRate: string;
  note: string;
}

/** A return of capital has one figure to type, its total received: its problems go there. */
const OWN_FIELDS: DraftFieldOverrides = {
  AmountNotPositive: "quantity",
  AmountOutOfRange: "quantity",
  TotalAmountNotPositive: "quantity",
};

/**
 * ROC-030 — state of the form that corrects a return of capital. The core checks what is
 * typed as it changes and answers the cash it would credit (TRX-062); the form shows the
 * first problem where it belongs (TRX-067) and decides nothing itself.
 */
export function useEditReturnOfCapital({
  returnOfCapital,
  onSubmitSuccess,
}: UseEditReturnOfCapitalProps) {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();

  const [formData, setFormData] = useState<EditReturnOfCapitalFormData>(() => ({
    date: returnOfCapital.date,
    amount: returnOfCapital.amount,
    exchangeRate: returnOfCapital.exchangeRate,
    note: returnOfCapital.note,
  }));
  const [error, setError] = useState<I18nMessage | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);

  // ROC-010 — a total in the account's currency is one at a rate of one, whatever is typed.
  const { transactionId, accountId, assetId, amountInAccountCurrency } = returnOfCapital;
  const exchangeRate = amountInAccountCurrency ? "1" : formData.exchangeRate;
  // The total received travels as the draft's quantity. The draft changes only when one of
  // its values does: a caller's re-render is not a change.
  const draft = useMemo<TransactionDraft>(
    () => ({
      kind: "ReturnOfCapital",
      account_id: accountId,
      asset_id: assetId,
      date: formData.date,
      quantity: decimalToQuantity(formData.amount, MONEY_DECIMALS),
      entered: {
        mode: "UnitPrice",
        unit_price: 0,
        exchange_rate: decimalToMicro(exchangeRate),
        fees: 0,
      },
      correcting: transactionId,
    }),
    [transactionId, accountId, assetId, formData.date, formData.amount, exchangeRate],
  );
  const check = useTransactionDraftCheck(draft);
  const problemDisplay = useDraftProblemDisplay(
    check.problem,
    check.problemMessage,
    "price",
    OWN_FIELDS,
  );
  const touch = problemDisplay.touch;

  const handleChange = useCallback(
    (field: keyof EditReturnOfCapitalFormData, value: string) => {
      setFormData((previous) => ({ ...previous, [field]: value }));
      if (field === "date") touch("date");
      if (field === "amount") touch("quantity");
      if (field === "exchangeRate") touch("exchangeRate");
    },
    [touch],
  );

  const handleSubmit = useCallback(
    async (event: React.FormEvent) => {
      event.preventDefault();
      if (!check.preview) return;
      setError(null);
      setIsSubmitting(true);
      try {
        const result = await returnOfCapitalGateway.correctReturnOfCapital({
          account_id: accountId,
          transaction_id: transactionId,
          date: formData.date,
          amount_micros: decimalToMicro(formData.amount),
          exchange_rate: decimalToMicro(exchangeRate),
          note: formData.note || null,
        });
        if (result.status === "error") {
          logger.error("[useEditReturnOfCapital] correctReturnOfCapital failed", {
            error: result.error,
          });
          setError(returnOfCapitalErrorToI18n(result.error));
          return;
        }
        showSnackbar(t("return_of_capital.updated"), "success");
        onSubmitSuccess();
      } finally {
        setIsSubmitting(false);
      }
    },
    [
      check.preview,
      accountId,
      transactionId,
      formData,
      exchangeRate,
      onSubmitSuccess,
      showSnackbar,
      t,
    ],
  );

  return {
    formData,
    /** The cash the core would credit to the account, formatted; null while unknown. */
    totalDisplay: check.preview ? microToFormatted(check.preview.total_amount) : null,
    fieldErrors: problemDisplay.fieldErrors,
    problemHint: problemDisplay.hint,
    error: error ?? problemDisplay.alert,
    isSubmitting,
    isFormValid: check.isClean,
    handleChange,
    handleSubmit,
  };
}
