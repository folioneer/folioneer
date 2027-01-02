import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Transaction } from "@/bindings";
import { useMissingDeposit } from "@/lib/depositRequest";
import { logger } from "@/lib/logger";
import {
  decimalToMicro,
  decimalToQuantity,
  microToExactDecimal,
  microToFieldDecimal,
  microToFormatted,
  quantityToFieldDecimal,
} from "@/lib/microUnits";
import { whenRefused } from "@/lib/whenRefused";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { I18nMessage } from "@/ui/format/i18n";
import { transactionGateway } from "../gateway";
import { purchaseErrorToI18n, takeOutRefusal } from "../shared/transactionErrors";
import type { TransactionEntryMode, TransactionFormData } from "../shared/types";
import { type DraftField, useDraftProblemDisplay } from "../shared/useDraftProblemDisplay";
import { useTransactions } from "../useTransactions";
import { useCorrectionDraft } from "./useCorrectionDraft";

interface UseEditTransactionModalProps {
  transaction: Transaction;
  /** An asset's reference, named by a sale's refusal for lack of units (SEL-046). */
  referenceOf: (assetId: string) => string;
  onSubmitSuccess?: () => void;
}

/**
 * Populates the form from an existing Transaction (micro-units → decimal strings)
 * and submits via correctTransaction (TRX-031, TRX-033).
 */
export function useEditTransactionModal({
  transaction,
  referenceOf,
  onSubmitSuccess,
}: UseEditTransactionModalProps) {
  const { t, i18n } = useTranslation();
  const showSnackbar = useSnackbar();
  const { correctTransaction } = useTransactions();

  const isOpeningBalance = transaction.transaction_type === "OpeningBalance";
  // FRA-030 — a Fraction is corrected as a sale is: its fraction, its cash as the total.
  const isFraction = transaction.transaction_type === "Fraction";
  const isSell = transaction.transaction_type === "Sell" || isFraction;
  // TRX-061 / SEL-051 — total-entry correction is offered only for the two
  // securities trades whose total decomposes into a derived unit price.
  const isTotalEntryEligible = transaction.transaction_type === "Purchase" || isSell;

  const [formData, setFormData] = useState<TransactionFormData>(() => ({
    accountId: transaction.account_id,
    assetId: transaction.asset_id,
    date: transaction.date,
    // TRX-051: for OpeningBalance, unitPrice field is repurposed to hold the total cost
    quantity: quantityToFieldDecimal(transaction.quantity),
    unitPrice: isOpeningBalance
      ? microToFieldDecimal(transaction.total_amount)
      : microToFieldDecimal(transaction.unit_price),
    // FXR-043 — an opening balance kept at a rate of one has none to show: between two
    // currencies it is asked for.
    exchangeRate:
      isOpeningBalance && transaction.exchange_rate === 1_000_000
        ? ""
        : microToFieldDecimal(transaction.exchange_rate),
    fees: microToFieldDecimal(transaction.fees),
    note: transaction.note ?? "",
  }));

  const [error, setError] = useState<I18nMessage | null>(null);
  // SEL-046 — a sale's correction refused for lack of units, under the quantity until the
  // date or the quantity changes.
  const [quantityRefusal, setQuantityRefusal] = useState<I18nMessage | null>(null);
  const clearError = useCallback(() => setError(null), []);
  const askDeposit = useMissingDeposit(error, clearError, formData);
  const [isSubmitting, setIsSubmitting] = useState(false);
  // MKT-052 — edit mode always starts OFF, regardless of the global toggle.
  // The user can manually opt in per-edit; the prior price record is independent (MKT-059).
  const [recordPrice, setRecordPrice] = useState<boolean>(false);
  // TRX-061 / SEL-051 — entry mode: unit price typed (default) or all-in total typed.
  // FRA-030 — a Fraction's cash is the broker's figure: typed as its total, kept as it is.
  const [entryMode, setEntryMode] = useState<TransactionEntryMode>(isFraction ? "total" : "price");
  const [totalAmountInput, setTotalAmountInput] = useState(() =>
    isFraction ? microToFieldDecimal(transaction.total_amount) : "",
  );

  const isTotalMode = isTotalEntryEligible && entryMode === "total";

  const { draft, openingDraft, preview, isClean, problem, problemMessage } = useCorrectionDraft({
    transaction,
    formData,
    tradeKind: isTotalEntryEligible ? (isSell ? "Sell" : "Purchase") : null,
    isTotalMode,
    totalAmountInput,
  });

  // TRX-067 — the first problem is shown on its field once typed in, as a hint before.
  const problemDisplay = useDraftProblemDisplay(
    problem,
    problemMessage,
    isTotalMode ? "total" : "price",
  );
  const touch = problemDisplay.touch;
  // The form's one amount field shows a total cost's problem (TRX-051).
  const fieldErrors = useMemo(
    () =>
      isOpeningBalance
        ? { ...problemDisplay.fieldErrors, unitPrice: problemDisplay.fieldErrors.totalCost }
        : problemDisplay.fieldErrors,
    [isOpeningBalance, problemDisplay.fieldErrors],
  );

  const entered = useMemo(
    () => ({
      quantity: decimalToQuantity(formData.quantity),
      priceMicro: decimalToMicro(formData.unitPrice),
      rateMicro: decimalToMicro(formData.exchangeRate),
      feesMicro: isOpeningBalance ? 0 : decimalToMicro(formData.fees),
    }),
    [formData, isOpeningBalance],
  );
  // TRX-063/066 — saving follows the check of the latest draft.
  const isFormValid = isClean && quantityRefusal === null;
  // TRX-051 — an opening balance's amount field holds its total cost, shown as typed; every
  // other total is the core's.
  const totalMicro = isTotalEntryEligible ? (preview?.total_amount ?? 0) : entered.priceMicro;

  const handleChange = useCallback(
    (field: keyof TransactionFormData, value: string) => {
      setFormData((prev) => ({ ...prev, [field]: value }));
      if (field === "date" || field === "quantity") setQuantityRefusal(null);
      const typed: Partial<Record<keyof TransactionFormData, DraftField>> = {
        date: "date",
        quantity: "quantity",
        unitPrice: isOpeningBalance ? "totalCost" : "unitPrice",
        exchangeRate: "exchangeRate",
        fees: "fees",
      };
      const draftField = typed[field];
      if (draftField) touch(draftField);
    },
    [touch, isOpeningBalance],
  );

  const handleTotalAmountChange = useCallback(
    (value: string) => {
      setTotalAmountInput(value);
      touch("total");
    },
    [touch],
  );

  // TRX-061 — switching modes carries over what the user currently sees: price →
  // total seeds the total input from the computed total; total → price seeds the
  // unit-price field from the derived price. Otherwise the target keeps its content.
  const handleEntryModeChange = useCallback(
    (mode: TransactionEntryMode) => {
      if (mode === entryMode) return;
      if (mode === "total") {
        if (preview && preview.unit_price > 0) {
          setTotalAmountInput(microToFieldDecimal(preview.total_amount));
        }
      } else if (preview && preview.unit_price > 0) {
        setFormData((prev) => ({ ...prev, unitPrice: microToFieldDecimal(preview.unit_price) }));
      }
      setEntryMode(mode);
    },
    [entryMode, preview],
  );

  const doSubmit = useCallback(async () => {
    if (isOpeningBalance ? !isClean : !preview) {
      setError(problemMessage);
      return;
    }

    setError(null);
    setIsSubmitting(true);

    try {
      const result = await correctTransaction(transaction.id, transaction.account_id, {
        date: formData.date,
        quantity: entered.quantity,
        unit_price: isOpeningBalance ? 0 : (preview?.unit_price ?? entered.priceMicro),
        exchange_rate: openingDraft ? openingDraft.exchange_rate : entered.rateMicro,
        fees: entered.feesMicro,
        // TRX-051 / TRX-061 / SEL-051 — an opening balance's total cost, or a total
        // typed in total mode, is sent as is; the backend derives the unit price.
        total_amount: isOpeningBalance
          ? entered.priceMicro
          : draft && draft.entered.mode === "Total"
            ? draft.entered.total
            : null,
        note: isOpeningBalance ? null : formData.note || null,
      });

      if (result.error) {
        const takenOut =
          isSell && result.refusal
            ? takeOutRefusal(
                result.refusal,
                referenceOf(formData.assetId),
                formData.date,
                i18n.language,
              )
            : null;
        if (takenOut) setQuantityRefusal(takenOut);
        // CSH-081 — a purchase corrected without enough cash reads as a new one refused.
        else if (transaction.transaction_type === "Purchase" && result.refusal)
          setError(purchaseErrorToI18n(result.refusal));
        else setError(result.error);
        return;
      }

      // MKT-055/061 — record price separately when opt-in is on and price is non-zero (best-effort)
      const recordedPrice = preview?.unit_price ?? entered.priceMicro;
      if (recordPrice && recordedPrice > 0) {
        whenRefused(
          transactionGateway.recordAssetPrice(
            transaction.asset_id,
            formData.date,
            parseFloat(microToExactDecimal(recordedPrice)),
          ),
          (error) => logger.warn("Failed to record asset price after correction", { error }),
        );
      }

      showSnackbar(t("transaction.success_updated"), "success");
      onSubmitSuccess?.();
    } finally {
      setIsSubmitting(false);
    }
  }, [
    formData,
    draft,
    entered,
    preview,
    isClean,
    openingDraft,
    problemMessage,
    recordPrice,
    isOpeningBalance,
    correctTransaction,
    transaction.id,
    transaction.account_id,
    transaction.asset_id,
    transaction.transaction_type,
    isSell,
    referenceOf,
    i18n.language,
    t,
    onSubmitSuccess,
    showSnackbar,
  ]);

  const handleSubmit = useCallback(
    async (e: React.FormEvent) => {
      e.preventDefault();
      await doSubmit();
    },
    [doSubmit],
  );

  return {
    isFraction,
    formData,
    /** Total amount formatted for display. For OpeningBalance, equals total cost (TRX-051). */
    totalAmountDisplay: microToFormatted(totalMicro),
    error: error ?? problemDisplay.alert,
    /** CSH-081A — opens the deposit a purchase lacks; null without such a refusal. */
    askDeposit,
    isSubmitting,
    isFormValid,
    recordPrice,
    setRecordPrice,
    // TRX-061 / SEL-051 — total-entry correction (Purchase / Sell only).
    isTotalEntryEligible,
    isTotalMode,
    entryMode,
    handleEntryModeChange,
    totalAmountInput,
    handleTotalAmountChange,
    /** TRX-067 — the first problem as an error on the field it concerns, once typed in. */
    fieldErrors: quantityRefusal ? { ...fieldErrors, quantity: quantityRefusal } : fieldErrors,
    /** TRX-067 — what to enter, for a field not typed in yet. */
    problemHint: problemDisplay.hint,
    /** Derived unit price shown read-only while in total-entry mode. */
    unitPriceDisplay: preview ? microToFormatted(preview.unit_price) : "—",
    handleChange,
    handleSubmit,
  };
}
