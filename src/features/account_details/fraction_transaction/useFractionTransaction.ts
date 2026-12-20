import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { AccountError, FractionDTO, FractionView, Transaction } from "@/bindings";
import { getLastOperationDate, setLastOperationDate } from "@/lib/lastOperationDateStorage";
import { logger } from "@/lib/logger";
import { decimalToMicro, decimalToQuantity } from "@/lib/microUnits";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { I18nMessage } from "@/ui/format/i18n";
import { useLatestCheck } from "@/ui/hooks/useLatestCheck";
import { accountDetailsGateway } from "../gateway";
import { fractionErrorToI18n } from "../shared/recordingErrors";
import type { FractionTarget } from "../shared/types";
import { validateDate } from "../shared/validateCashForm";

/** A figure as typed: digits, an optional point and sign. */
const FIGURE = /^[+-]?(\d+\.?\d*|\.\d+)$/;
const CHECK_FAILED: I18nMessage = { key: "error.Unknown" };

interface UseFractionTransactionProps {
  accountId: string;
  target: FractionTarget;
  onSubmitSuccess?: () => void;
}

/** FRA-010 / FRA-013A — a Fraction recorded alone, as typed. */
export interface FractionAloneFormData {
  quantity: string;
  cash: string;
  paidOn: string;
  /** The operation it belongs to: that line's id, or empty for none. */
  operationId: string;
  note: string;
}

/**
 * FRA-010 / FRA-013A / FRA-025A — the form of a Fraction recorded alone from its holding:
 * the operations the core offers, the core's preview of the Fraction as typed, and the
 * save. Any figure is sent, the core judging it (F32).
 */
export function useFractionTransaction({
  accountId,
  target,
  onSubmitSuccess,
}: UseFractionTransactionProps) {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();

  const [formData, setFormData] = useState<FractionAloneFormData>(() => ({
    quantity: "",
    cash: "",
    paidOn: getLastOperationDate(accountId),
    operationId: "",
    note: "",
  }));
  const [operations, setOperations] = useState<Transaction[]>([]);
  const [listProblem, setListProblem] = useState<I18nMessage | null>(null);
  const [error, setError] = useState<I18nMessage | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);

  // FRA-013A — the operations this holding's Fraction may name, read once as the form opens.
  useEffect(() => {
    let isMounted = true;
    accountDetailsGateway
      .getFractionOperations(accountId, target.assetId)
      .then((result) => {
        if (!isMounted) return;
        if (result.status === "ok") {
          setOperations(result.data);
          return;
        }
        logger.error("Failed to list the fraction's operations", { error: result.error });
        setListProblem(fractionErrorToI18n(result.error));
      })
      .catch((cause: unknown) => {
        logger.error("Failed to list the fraction's operations", { error: cause });
        if (isMounted) setListProblem(CHECK_FAILED);
      });
    return () => {
      isMounted = false;
    };
  }, [accountId, target.assetId]);

  // The Fraction as typed, once its figures and its day read as such.
  const draft = useMemo<FractionDTO | null>(() => {
    if (!FIGURE.test(formData.quantity.trim()) || !FIGURE.test(formData.cash.trim())) return null;
    if (validateDate(formData.paidOn) !== null) return null;
    return {
      account_id: accountId,
      asset_id: target.assetId,
      date: formData.paidOn,
      quantity: decimalToQuantity(formData.quantity),
      cash: decimalToMicro(formData.cash),
      operation_group_id: null,
      operation_id: formData.operationId === "" ? null : formData.operationId,
      note: null,
    };
  }, [
    accountId,
    target.assetId,
    formData.quantity,
    formData.cash,
    formData.paidOn,
    formData.operationId,
  ]);

  const logFailure = useCallback(
    (cause: unknown) => logger.error("Failed to preview the fraction", { error: cause }),
    [],
  );
  // FRA-025A — the core previews the Fraction, nothing written.
  const check = useLatestCheck<FractionDTO, FractionView, AccountError>(
    draft,
    accountDetailsGateway.previewFraction,
    logFailure,
  );
  const problem = useMemo<I18nMessage | null>(() => {
    if (check.failed) return CHECK_FAILED;
    return check.error === null ? null : fractionErrorToI18n(check.error);
  }, [check.failed, check.error]);

  // A list that could not be read is said and blocks the save: "none" would not be a choice.
  const isFormValid = draft !== null && check.data !== null && listProblem === null;

  const handleChange = useCallback((field: keyof FractionAloneFormData, value: string) => {
    setError(null);
    setFormData((prev) => ({ ...prev, [field]: value }));
  }, []);

  const handleSubmit = useCallback(
    async (e: React.FormEvent) => {
      e.preventDefault();
      // Saving follows the preview: without a clean answer there is nothing to record.
      if (draft === null || check.data === null || listProblem !== null) return;
      setError(null);
      setIsSubmitting(true);
      try {
        const result = await accountDetailsGateway.recordFraction({
          ...draft,
          note: formData.note || null,
        });
        if (result.status === "error") {
          logger.error("[useFractionTransaction] recordFraction failed", { error: result.error });
          setError(fractionErrorToI18n(result.error));
          return;
        }
        setLastOperationDate(accountId, formData.paidOn);
        showSnackbar(t("fraction.recorded"), "success");
        onSubmitSuccess?.();
      } finally {
        setIsSubmitting(false);
      }
    },
    [
      draft,
      check.data,
      listProblem,
      formData.note,
      formData.paidOn,
      accountId,
      showSnackbar,
      t,
      onSubmitSuccess,
    ],
  );

  return {
    formData,
    operations,
    preview: check.data,
    error: error ?? listProblem ?? problem,
    isSubmitting,
    isFormValid,
    handleChange,
    handleSubmit,
  };
}
