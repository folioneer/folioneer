import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TransactionDraft } from "@/bindings";
import { logger } from "@/lib/logger";
import { decimalToMicro, decimalToQuantity, MONEY_DECIMALS } from "@/lib/microUnits";
import { formatAmount } from "@/lib/shownFigures";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { I18nMessage } from "@/ui/format/i18n";
import { accountDetailsGateway } from "../gateway";
import { dividendDraftMessage, dividendErrorToI18n } from "../shared/incomeErrors";
import { type DraftFieldOverrides, useDraftProblemDisplay } from "../shared/useDraftProblemDisplay";
import { usePaymentCurrency } from "../shared/usePaymentCurrency";
import { useTransactionDraftCheck } from "../shared/useTransactionDraftCheck";

/** The recorded dividend being corrected (DIV-040): its account and paying asset are fixed. */
export interface EditedDividend {
  transactionId: string;
  accountId: string;
  assetId: string;
  date: string;
  /** Decimal strings, as the fields show them. */
  amount: string;
  exchangeRate: string;
  note: string;
  /** DIV-029 — its amount was recorded in the account's currency: it has no rate. */
  amountInAccountCurrency: boolean;
  /** The stored unit price, in micro-units: carried back unchanged. */
  unitPriceMicro: number;
}

interface UseEditDividendProps {
  dividend: EditedDividend;
  assetCurrency: string;
  accountCurrency: string;
  /** Called once the correction is recorded (the caller closes and refreshes). */
  onSubmitSuccess: () => void;
}

interface EditDividendFormData {
  date: string;
  amount: string;
  exchangeRate: string;
  note: string;
}

/**
 * DIV-022 — a dividend has no unit price nor total to type: an amount that converts to
 * nothing is the amount's to fix.
 */
const DIVIDEND_FIELDS: DraftFieldOverrides = {
  AmountNotPositive: "quantity",
  TotalAmountNotPositive: "quantity",
};

/**
 * DIV-040 — state of the dividend correction dialog. The core checks what is typed as
 * it changes and returns the total it would credit (TRX-062); the form shows the first
 * problem where it belongs (TRX-067) and decides nothing itself.
 */
export function useEditDividend({
  dividend,
  assetCurrency,
  accountCurrency,
  onSubmitSuccess,
}: UseEditDividendProps) {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();

  const [formData, setFormData] = useState<EditDividendFormData>(() => ({
    date: dividend.date,
    amount: dividend.amount,
    exchangeRate: dividend.exchangeRate,
    note: dividend.note,
  }));
  const [error, setError] = useState<I18nMessage | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);

  const payment = usePaymentCurrency(
    assetCurrency,
    accountCurrency,
    dividend.amountInAccountCurrency,
  );
  const { showExchangeRate, amountCurrency } = payment;
  // DIV-029 — an amount in the account's currency has no rate.
  const exchangeRate = showExchangeRate ? decimalToMicro(formData.exchangeRate) : null;

  // The amount travels as the draft's quantity, as a dividend correction carries it. The
  // draft changes only when one of its values does: a caller's re-render is not a change.
  const { transactionId, accountId, assetId, unitPriceMicro } = dividend;
  const draft = useMemo<TransactionDraft>(
    () => ({
      kind: "Dividend",
      account_id: accountId,
      asset_id: assetId,
      date: formData.date,
      quantity: decimalToQuantity(formData.amount, MONEY_DECIMALS),
      currency: amountCurrency,
      entered: {
        mode: "UnitPrice",
        unit_price: unitPriceMicro,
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
      unitPriceMicro,
      formData.date,
      formData.amount,
      amountCurrency,
      exchangeRate,
    ],
  );
  const check = useTransactionDraftCheck(draft);
  const problemDisplay = useDraftProblemDisplay(
    check.problem,
    dividendDraftMessage(check.problem, check.problemMessage),
    "price",
    DIVIDEND_FIELDS,
  );
  const touch = problemDisplay.touch;

  const handleChange = useCallback(
    (field: keyof EditDividendFormData, value: string) => {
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
        const result = await accountDetailsGateway.correctTransaction(
          dividend.transactionId,
          dividend.accountId,
          {
            date: formData.date,
            quantity: decimalToQuantity(formData.amount, MONEY_DECIMALS),
            unit_price: dividend.unitPriceMicro,
            currency: amountCurrency,
            exchange_rate: exchangeRate,
            fees: 0,
            total_amount: null,
            note: formData.note || null,
          },
        );
        if (result.status === "error") {
          logger.error("[useEditDividend] correctTransaction failed", { error: result.error });
          setError(dividendErrorToI18n(result.error));
          return;
        }
        showSnackbar(t("dividend.updated"), "success");
        onSubmitSuccess();
      } finally {
        setIsSubmitting(false);
      }
    },
    [
      check.preview,
      dividend,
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
    /** The total the core would credit to the account, formatted; null while unknown. */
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
