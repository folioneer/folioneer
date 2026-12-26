import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { getLastOperationDate, setLastOperationDate } from "@/lib/lastOperationDateStorage";
import { logger } from "@/lib/logger";
import { decimalToMicro } from "@/lib/microUnits";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { I18nMessage } from "@/ui/format/i18n";
import type { PayingAsset } from "../shared/types";
import { usePaymentCurrency } from "../shared/usePaymentCurrency";
import { returnOfCapitalGateway } from "./gateway";
import { returnOfCapitalErrorToI18n } from "./presenter";

interface UseReturnOfCapitalProps {
  accountId: string;
  accountCurrency: string;
  heldAssets: PayingAsset[];
  /** Called once recorded by the primary button (the caller closes and refreshes). */
  onSubmitSuccess?: () => void;
  /** Called once recorded by "add another" (the caller refreshes, the form stays open). */
  onRecorded?: () => void;
}

interface ReturnOfCapitalFormData {
  assetId: string;
  date: string;
  amount: string;
  exchangeRate: string;
  note: string;
}

/**
 * #554's mock — state of the form that records a return of capital (ROC-010). The core
 * decides what it lowers and credits; the form only says what was received.
 */
export function useReturnOfCapital({
  accountId,
  accountCurrency,
  heldAssets,
  onSubmitSuccess,
  onRecorded,
}: UseReturnOfCapitalProps) {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();

  const [formData, setFormData] = useState<ReturnOfCapitalFormData>(() => ({
    assetId: "",
    date: getLastOperationDate(accountId),
    amount: "",
    exchangeRate: "",
    note: "",
  }));
  const [error, setError] = useState<I18nMessage | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);
  const selectedAsset = useMemo(
    () => heldAssets.find((asset) => asset.assetId === formData.assetId) ?? null,
    [heldAssets, formData.assetId],
  );

  const payment = usePaymentCurrency(selectedAsset?.assetCurrency ?? null, accountCurrency);
  const { showExchangeRate, amountCurrency } = payment;

  // The form only asks that its fields be filled: what they hold is the core's to judge.
  const isFormValid =
    formData.assetId !== "" &&
    formData.date !== "" &&
    formData.amount !== "" &&
    (!showExchangeRate || formData.exchangeRate !== "");

  const handleChange = useCallback((field: keyof ReturnOfCapitalFormData, value: string) => {
    // TRX-023A — a rate typed for another asset is not proposed for this one.
    setFormData((previous) => ({
      ...previous,
      ...(field === "assetId" ? { exchangeRate: "" } : {}),
      [field]: value,
    }));
  }, []);

  // Records it; true once recorded, false when the core refuses (the reason is kept as
  // state). Shared by the primary button and "add another".
  const record = useCallback(async (): Promise<boolean> => {
    // What the buttons are disabled for is not sent.
    if (!isFormValid) return false;

    setError(null);
    setIsSubmitting(true);
    try {
      const result = await returnOfCapitalGateway.recordReturnOfCapital({
        account_id: accountId,
        asset_id: formData.assetId,
        date: formData.date,
        amount_micros: decimalToMicro(formData.amount),
        // ROC-010 — a total in the account's currency has no rate.
        currency: amountCurrency,
        exchange_rate: showExchangeRate ? decimalToMicro(formData.exchangeRate) : null,
        note: formData.note || null,
      });
      if (result.status === "error") {
        logger.error("[useReturnOfCapital] recordReturnOfCapital failed", {
          error: result.error,
        });
        setError(returnOfCapitalErrorToI18n(result.error));
        return false;
      }
      setLastOperationDate(accountId, formData.date);
      showSnackbar(t("return_of_capital.recorded"), "success");
      return true;
    } finally {
      setIsSubmitting(false);
    }
  }, [accountId, formData, t, showSnackbar, showExchangeRate, amountCurrency, isFormValid]);

  const handleSubmit = useCallback(
    async (event: React.FormEvent) => {
      event.preventDefault();
      if (await record()) {
        onSubmitSuccess?.();
      }
    },
    [record, onSubmitSuccess],
  );

  // Records and keeps the form open for the next one: the asset and the date stay, the
  // amount, the rate and the note are cleared.
  const handleAddAnother = useCallback(async () => {
    if (await record()) {
      onRecorded?.();
      setFormData((previous) => ({ ...previous, amount: "", exchangeRate: "", note: "" }));
    }
  }, [record, onRecorded]);

  return {
    formData,
    error,
    isSubmitting,
    isFormValid,
    ...payment,
    handleChange,
    handleSubmit,
    handleAddAnother,
  };
}
