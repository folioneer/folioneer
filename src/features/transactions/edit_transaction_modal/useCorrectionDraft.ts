import { useCallback, useMemo } from "react";
import type {
  OpeningBalanceDraft,
  Transaction,
  TransactionDraft,
  TransactionDraftError,
  TransactionPreview,
} from "@/bindings";
import { logger } from "@/lib/logger";
import { decimalToMicro, decimalToQuantity } from "@/lib/microUnits";
import type { I18nMessage } from "@/ui/format/i18n";
import { useLatestCheck } from "@/ui/hooks/useLatestCheck";
import { transactionGateway } from "../gateway";
import { transactionDraftErrorToI18n } from "../shared/transactionErrors";
import type { TransactionFormData } from "../shared/types";
import { toTransactionDraft, useTransactionDraftCheck } from "../shared/useTransactionDraftCheck";

interface CorrectionDraftProps {
  transaction: Transaction;
  formData: TransactionFormData;
  /** The kind the core checks a trade as; null for a type without a draft check of a trade. */
  tradeKind: TransactionDraft["kind"] | null;
  isTotalMode: boolean;
  totalAmountInput: string;
}

interface CorrectionDraft {
  /** The purchase or the sale as typed. */
  draft: TransactionDraft | null;
  /** The opening balance as typed. */
  openingDraft: OpeningBalanceDraft | null;
  /** The unit price and the total a trade would record. */
  preview: TransactionPreview | null;
  /** True once the latest draft checks clean. */
  isClean: boolean;
  problem: TransactionDraftError | null;
  problemMessage: I18nMessage | null;
}

/** The correction as it is typed, checked by the core each time it changes (TRX-063, TRX-066). */
export function useCorrectionDraft({
  transaction,
  formData,
  tradeKind,
  isTotalMode,
  totalAmountInput,
}: CorrectionDraftProps): CorrectionDraft {
  const isOpeningBalance = transaction.transaction_type === "OpeningBalance";

  // TRX-063 — a purchase or sale correction follows the draft check, which
  // returns the unit price and total it would record; a corrected sale is not checked for
  // oversell (SEL-030).
  const draft = useMemo(
    () =>
      tradeKind
        ? toTransactionDraft(
            tradeKind,
            formData,
            isTotalMode ? "total" : "price",
            totalAmountInput,
            transaction.id,
          )
        : null,
    [tradeKind, formData, isTotalMode, totalAmountInput, transaction.id],
  );
  const check = useTransactionDraftCheck(draft);

  // TRX-066 — a corrected opening balance follows its own draft check: the amount field
  // holds its total cost (TRX-051); a cost or a rate not typed is sent as none, never as 0.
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
            exchange_rate:
              formData.exchangeRate.trim() === "" ? null : decimalToMicro(formData.exchangeRate),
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

  return {
    draft,
    openingDraft,
    preview: check.preview,
    isClean: isOpeningBalance ? openingCheck.data !== null : check.isClean,
    problem: isOpeningBalance ? openingCheck.error : check.problem,
    problemMessage: isOpeningBalance ? openingProblemMessage : check.problemMessage,
  };
}
