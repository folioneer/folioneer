import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TransactionDraft } from "@/bindings";
import { logger } from "@/lib/logger";
import { decimalToMicro, decimalToQuantity, MONEY_DECIMALS } from "@/lib/microUnits";
import { formatAmount } from "@/lib/shownFigures";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { I18nMessage } from "@/ui/format/i18n";
import { type DraftFieldOverrides, useDraftProblemDisplay } from "../shared/useDraftProblemDisplay";
import { usePaymentCurrency } from "../shared/usePaymentCurrency";
import { useTransactionDraftCheck } from "../shared/useTransactionDraftCheck";
import { returnOfCapitalGateway } from "./gateway";
import { type EditedReturnOfCapital, returnOfCapitalErrorToI18n } from "./presenter";

interface UseEditReturnOfCapitalProps {
  returnOfCapital: EditedReturnOfCapital;
  assetCurrency: string;
  accountCurrency: string;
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
  assetCurrency,
  accountCurrency,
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

  const { transactionId, accountId, assetId } = returnOfCapital;
  const payment = usePaymentCurrency(
    assetCurrency,
    accountCurrency,
    returnOfCapital.amountInAccountCurrency,
  );
  const { showExchangeRate, amountCurrency } = payment;
  // ROC-010 — a total in the account's currency has no rate.
  const exchangeRate = showExchangeRate ? decimalToMicro(formData.exchangeRate) : null;
  // The total received travels as the draft's quantity. The draft changes only when one of
  // its values does: a caller's re-render is not a change.
  const draft = useMemo<TransactionDraft>(
    () => ({
      kind: "ReturnOfCapital",
      account_id: accountId,
      asset_id: assetId,
      date: formData.date,
      quantity: decimalToQuantity(formData.amount, MONEY_DECIMALS),
      currency: amountCurrency,
      entered: {
        mode: "UnitPrice",
        unit_price: 0,
        // A rate of 0 is one not typed.
        exchange_rate: exchangeRate ?? 0,
        fees: 0,
      },
      correcting: transactionId,
    }),
    [
      transactionId,
      accountId,
      assetId,
      formData.date,
      formData.amount,
      amountCurrency,
      exchangeRate,
    ],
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
          currency: amountCurrency,
          exchange_rate: exchangeRate,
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
      amountCurrency,
      exchangeRate,
      onSubmitSuccess,
      showSnackbar,
      t,
    ],
  );

  return {
    formData,
    ...payment,
    /** The cash the core would credit to the account, formatted; null while unknown. */
    totalDisplay: check.preview ? formatAmount(check.preview.total_amount) : null,
    fieldErrors: problemDisplay.fieldErrors,
    problemHint: problemDisplay.hint,
    error: error ?? problemDisplay.alert,
    isSubmitting,
    isFormValid: check.isClean,
    handleChange,
    handleSubmit,
  };
}
