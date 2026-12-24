import type React from "react";
import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { OpeningBalanceDraft } from "@/bindings";
import { transactionMutationErrorToI18n } from "@/features/transactions/shared/transactionErrors";
import { logger } from "@/lib/logger";
import { decimalToMicro, decimalToQuantity } from "@/lib/microUnits";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { todayIso } from "@/ui/format/date";
import type { I18nMessage } from "@/ui/format/i18n";
import { useLatestCheck } from "@/ui/hooks/useLatestCheck";
import { accountDetailsGateway } from "../gateway";
import { transactionDraftErrorToI18n } from "../shared/recordingErrors";
import { type DraftField, useDraftProblemDisplay } from "../shared/useDraftProblemDisplay";

interface UseOpenBalanceProps {
  accountId: string;
  assetId: string;
  onSubmitSuccess?: () => void;
}

export interface OpenBalanceFormData {
  accountId: string;
  assetId: string;
  date: string;
  quantity: string;
  totalCost: string;
  /** Asked only when the asset is not in the account's currency (TRX-014). */
  exchangeRate: string;
}

export function useOpenBalance({ accountId, assetId, onSubmitSuccess }: UseOpenBalanceProps) {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();

  const [formData, setFormData] = useState<OpenBalanceFormData>(() => ({
    accountId,
    assetId,
    date: todayIso(),
    quantity: "",
    totalCost: "",
    exchangeRate: "",
  }));
  const [error, setError] = useState<I18nMessage | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);

  // TRX-066 — the core checks the draft each time it changes: saving is enabled once the
  // latest draft checks clean, and the core says whether a zero cost calls for the warning
  // (TRX-065). A total cost or a rate not typed is sent as none, never as 0.
  const draft = useMemo<OpeningBalanceDraft>(
    () => ({
      account_id: formData.accountId,
      asset_id: formData.assetId,
      date: formData.date,
      quantity: decimalToQuantity(formData.quantity),
      total_cost: formData.totalCost.trim() === "" ? null : decimalToMicro(formData.totalCost),
      exchange_rate:
        formData.exchangeRate.trim() === "" ? null : decimalToMicro(formData.exchangeRate),
    }),
    [formData],
  );
  const logCheckFailure = useCallback(
    (cause: unknown) =>
      logger.error("[useOpenBalance] opening balance draft check failed", { error: cause }),
    [],
  );
  const check = useLatestCheck(
    draft,
    accountDetailsGateway.validateOpeningBalanceDraft,
    logCheckFailure,
  );
  const isFormValid = check.data !== null;
  const zeroCostWarning = check.data?.zero_cost ?? false;
  // TRX-067 — the first problem is shown on its field once typed in, as a hint before; a
  // check that could not run is said beside the actions.
  const problemMessage = useMemo<I18nMessage | null>(() => {
    if (check.failed) return { key: "error.Unknown" };
    return check.error ? transactionDraftErrorToI18n(check.error) : null;
  }, [check.failed, check.error]);
  const problemDisplay = useDraftProblemDisplay(check.error, problemMessage);
  const touch = problemDisplay.touch;

  const handleChange = useCallback(
    (field: keyof OpenBalanceFormData, value: string) => {
      setFormData((prev) => ({
        ...prev,
        // TRX-015 — a rate belongs to the asset it was typed for.
        ...(field === "assetId" ? { exchangeRate: "" } : {}),
        [field]: value,
      }));
      const typed: Partial<Record<keyof OpenBalanceFormData, DraftField>> = {
        date: "date",
        quantity: "quantity",
        totalCost: "totalCost",
        exchangeRate: "exchangeRate",
      };
      const draftField = typed[field];
      if (draftField) touch(draftField);
    },
    [touch],
  );

  const handleSubmit = useCallback(
    async (e: React.SyntheticEvent) => {
      e.preventDefault();
      setError(null);
      setIsSubmitting(true);
      try {
        const result = await accountDetailsGateway.openHolding({
          account_id: formData.accountId,
          asset_id: formData.assetId,
          date: formData.date,
          quantity: draft.quantity,
          total_cost: draft.total_cost ?? 0,
          exchange_rate: draft.exchange_rate,
        });
        if (result.status === "ok") {
          showSnackbar(t("open_balance.success_created"), "success");
          onSubmitSuccess?.();
        } else {
          logger.error("[useOpenBalance] openHolding failed", {
            error: result.error,
          });
          setError(transactionMutationErrorToI18n(result.error));
        }
      } finally {
        setIsSubmitting(false);
      }
    },
    [formData, draft, onSubmitSuccess, showSnackbar, t],
  );

  return {
    formData,
    error: error ?? problemDisplay.alert,
    /** TRX-067 — the first problem as an error on the field it concerns, once typed in. */
    fieldErrors: problemDisplay.fieldErrors,
    /** TRX-067 — what to enter, for a field not typed in yet. */
    problemHint: problemDisplay.hint,
    isSubmitting,
    isFormValid,
    zeroCostWarning,
    handleChange,
    handleSubmit,
  };
}
