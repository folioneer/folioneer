import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { OpeningBalanceDraft, Transaction } from "@/bindings";
import { logger } from "@/lib/logger";
import {
  decimalToMicro,
  decimalToQuantity,
  microToExactDecimal,
  microToFieldDecimal,
  microToFormatted,
  quantityToFieldDecimal,
} from "@/lib/microUnits";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { I18nMessage } from "@/ui/format/i18n";
import { useLatestCheck } from "@/ui/hooks/useLatestCheck";
import { transactionGateway } from "../gateway";
import { takeOutRefusal, transactionDraftErrorToI18n } from "../shared/presenter";
import type { TransactionEntryMode, TransactionFormData } from "../shared/types";
import { type DraftField, useDraftProblemDisplay } from "../shared/useDraftProblemDisplay";
import { toTransactionDraft, useTransactionDraftCheck } from "../shared/useTransactionDraftCheck";
import { useTransactions } from "../useTransactions";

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
    exchangeRate: microToFieldDecimal(transaction.exchange_rate),
    fees: microToFieldDecimal(transaction.fees),
    note: transaction.note ?? "",
  }));

  const [error, setError] = useState<I18nMessage | null>(null);
  // SEL-046 — a sale's correction refused for lack of units, under the quantity until the
  // date, the quantity or the asset changes.
  const [quantityRefusal, setQuantityRefusal] = useState<I18nMessage | null>(null);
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

  // TRX-063 — a purchase or sale correction follows the draft check, which
  // returns the unit price and total it would record; a corrected sale is not checked for
  // oversell (SEL-030).
  const draft = useMemo(
    () =>
      isTotalEntryEligible
        ? toTransactionDraft(
            isSell ? "Sell" : "Purchase",
            formData,
            isTotalMode ? "total" : "price",
            totalAmountInput,
            transaction.id,
          )
        : null,
    [isTotalEntryEligible, formData, isSell, isTotalMode, totalAmountInput, transaction.id],
  );
  const check = useTransactionDraftCheck(draft);
  const preview = check.preview;

  // TRX-066 — a corrected opening balance follows its own draft check: the amount field
  // holds its total cost (TRX-051), and one not typed yet is sent as none, never as 0.
  const openingDraft = useMemo<OpeningBalanceDraft | null>(
    () =>
      isOpeningBalance
        ? {
            account_id: formData.accountId,
            asset_id: formData.assetId,
            date: formData.date,
            quantity: decimalToQuantity(formData.quantity),
            total_cost:
              formData.unitPrice.trim() === "" ? null : decimalToMicro(formData.unitPrice),
          }
        : null,
    [isOpeningBalance, formData],
  );
  const logOpeningCheckFailure = useCallback(
    (cause: unknown) => logger.error("Failed to check the opening balance draft", { error: cause }),
    [],
  );
  const openingCheck = useLatestCheck(
    openingDraft,
    transactionGateway.validateOpeningBalanceDraft,
    logOpeningCheckFailure,
  );
  const openingProblemMessage = useMemo<I18nMessage | null>(() => {
    if (openingCheck.failed) return { key: "error.Unknown" };
    return openingCheck.error ? transactionDraftErrorToI18n(openingCheck.error) : null;
  }, [openingCheck.failed, openingCheck.error]);
  const problemMessage = isOpeningBalance ? openingProblemMessage : check.problemMessage;

  // TRX-067 — the first problem is shown on its field once typed in, as a hint before.
  const problemDisplay = useDraftProblemDisplay(
    isOpeningBalance ? openingCheck.error : check.problem,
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
      rateMicro: isOpeningBalance ? 1_000_000 : decimalToMicro(formData.exchangeRate),
      feesMicro: isOpeningBalance ? 0 : decimalToMicro(formData.fees),
    }),
    [formData, isOpeningBalance],
  );
  // TRX-063/066 — saving follows the check of the latest draft.
  const isFormValid =
    (isOpeningBalance ? openingCheck.data !== null : check.isClean) && quantityRefusal === null;
  // TRX-051 — an opening balance's amount field holds its total cost, shown as typed; every
  // other total is the core's.
  const totalMicro = isTotalEntryEligible ? (preview?.total_amount ?? 0) : entered.priceMicro;

  const handleChange = useCallback(
    (field: keyof TransactionFormData, value: string) => {
      setFormData((prev) => ({ ...prev, [field]: value }));
      if (field === "date" || field === "quantity" || field === "assetId") {
        setQuantityRefusal(null);
      }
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
    if (isOpeningBalance ? openingCheck.data === null : !preview) {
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
        exchange_rate: entered.rateMicro,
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
        else setError(result.error);
        return;
      }

      // MKT-055/061 — record price separately when opt-in is on and price is non-zero (best-effort)
      const recordedPrice = preview?.unit_price ?? entered.priceMicro;
      if (recordPrice && recordedPrice > 0) {
        transactionGateway
          .recordAssetPrice(
            transaction.asset_id,
            formData.date,
            parseFloat(microToExactDecimal(recordedPrice)),
          )
          .catch((e) =>
            logger.warn("Failed to record asset price after correction", {
              error: e,
            }),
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
    openingCheck.data,
    problemMessage,
    recordPrice,
    isOpeningBalance,
    correctTransaction,
    transaction.id,
    transaction.account_id,
    transaction.asset_id,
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
