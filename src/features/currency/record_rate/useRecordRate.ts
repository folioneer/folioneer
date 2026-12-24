import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import type { CurrencyRate } from "@/bindings";
import {
  decimalToDisplayed,
  decimalToNumber,
  microToFieldDecimal,
  typedToDecimal,
} from "@/lib/microUnits";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { I18nMessage } from "@/ui/format/i18n";
import { recordCurrencyRate, updateCurrencyRate } from "../gateway";
import { currencyErrorField, currencyErrorToI18n } from "../shared/presenter";

interface UseRecordRateArgs {
  fromCurrency: string;
  toCurrency: string;
  /** When present, the form runs in edit mode and calls `updateCurrencyRate` (FXR-052). */
  initialRate?: CurrencyRate;
  onSuccess: () => void;
}

interface UseRecordRateResult {
  date: string;
  rate: string;
  setDate: (value: string) => void;
  setRate: (value: string) => void;
  isSubmitting: boolean;
  error: I18nMessage | null;
  /** The field the core's refusal is told beside (FXR-029); null: at the foot of the form. */
  errorField: "date" | "rate" | null;
  isEditMode: boolean;
  submit: () => Promise<void>;
}

/** FXR-025/052 — record (create) or update (edit) a manual currency rate. */
export function useRecordRate({
  fromCurrency,
  toCurrency,
  initialRate,
  onSuccess,
}: UseRecordRateArgs): UseRecordRateResult {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();
  const isEditMode = initialRate !== undefined;
  const [date, setDateText] = useState(initialRate?.date ?? "");
  // NUM-010/011 — the field shows the decimal separator of the display language, a rate
  // being corrected with every decimal recorded (TRX-024).
  const [rate, setRateText] = useState(
    initialRate !== undefined ? decimalToDisplayed(microToFieldDecimal(initialRate.rate)) : "",
  );
  const [isSubmitting, setIsSubmitting] = useState(false);
  const [error, setError] = useState<I18nMessage | null>(null);
  const [errorField, setErrorField] = useState<"date" | "rate" | null>(null);
  // A refusal is the answer to what was sent: a field changed, it no longer holds.
  const clearRefusal = useCallback(() => {
    setError(null);
    setErrorField(null);
  }, []);
  const setDate = useCallback(
    (value: string) => {
      setDateText(value);
      clearRefusal();
    },
    [clearRefusal],
  );
  // NUM-011 — the field keeps what is typed.
  const setRate = useCallback(
    (typed: string) => {
      setRateText(typed);
      clearRefusal();
    },
    [clearRefusal],
  );

  const submit = useCallback(async () => {
    setIsSubmitting(true);
    clearRefusal();
    const rateValue = decimalToNumber(typedToDecimal(rate));

    const result =
      initialRate !== undefined
        ? await updateCurrencyRate(fromCurrency, toCurrency, initialRate.date, date, rateValue)
        : await recordCurrencyRate(fromCurrency, toCurrency, date, rateValue);

    if (result.status === "ok") {
      showSnackbar(t(isEditMode ? "currency.rate_updated" : "currency.rate_recorded"), "success");
      onSuccess();
    } else {
      setError(currencyErrorToI18n(result.error));
      setErrorField(currencyErrorField(result.error));
    }
    setIsSubmitting(false);
  }, [
    fromCurrency,
    toCurrency,
    date,
    rate,
    initialRate,
    isEditMode,
    onSuccess,
    showSnackbar,
    clearRefusal,
    t,
  ]);

  return { date, rate, setDate, setRate, isSubmitting, error, errorField, isEditMode, submit };
}
