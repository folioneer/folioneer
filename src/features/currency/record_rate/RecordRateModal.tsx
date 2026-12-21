import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import type { CurrencyRate } from "@/bindings";
import { Button } from "@/ui/components/button/Button";
import { DateField } from "@/ui/components/field/DateField";
import { TextField } from "@/ui/components/field/TextField";
import { Dialog } from "@/ui/components/modal/Dialog";
import type { I18nMessage } from "@/ui/format/i18n";
import { deleteCurrencyRate } from "../gateway";
import { currencyErrorToI18n, validateRateForm } from "../shared/presenter";
import { useRecordRate } from "./useRecordRate";

interface RecordRateModalProps {
  isOpen: boolean;
  fromCurrency: string;
  toCurrency: string;
  /** Edit mode (FXR-052): pre-fills date + rate and routes the submit to `updateCurrencyRate`. */
  initialRate?: CurrencyRate;
  onClose: () => void;
  onSuccess: () => void;
}

/** FXR-025/052 — record a new rate (create) or edit an existing one. */
export function RecordRateModal({
  isOpen,
  fromCurrency,
  toCurrency,
  initialRate,
  onClose,
  onSuccess,
}: RecordRateModalProps) {
  const { t } = useTranslation();
  const { date, rate, setDate, setRate, isSubmitting, error, errorField, isEditMode, submit } =
    useRecordRate({
      fromCurrency,
      toCurrency,
      initialRate,
      onSuccess,
    });

  // FXR-020–023 — the form's own checks: submit is disabled until they pass (FXR-020,
  // FXR-021), and each shows beside its field once the field is filled, so a pristine form
  // stays clean.
  const validation = validateRateForm({ fromCurrency, toCurrency, date, rate });
  const typedHint = (value: string, key: string | undefined) =>
    value.trim() !== "" && key !== undefined ? t(key) : undefined;
  // FXR-029 — the core's refusal beside the field it concerns; any other at the form's foot.
  const refusal = error ? t(error.key, error.vars) : undefined;
  const dateHint =
    typedHint(date, validation.errors.date) ?? (errorField === "date" ? refusal : undefined);
  const rateHint =
    typedHint(rate, validation.errors.rate) ?? (errorField === "rate" ? refusal : undefined);
  const footError = errorField === null ? refusal : undefined;

  const actions = (
    <>
      <Button variant="secondary" id="record-rate-cancel" onClick={onClose}>
        {t("action.cancel")}
      </Button>
      <Button
        type="button"
        variant="primary"
        id="record-rate-submit"
        data-testid="record-rate-submit"
        loading={isSubmitting}
        disabled={isSubmitting || !validation.isValid}
        onClick={() => void submit()}
      >
        {t("action.save")}
      </Button>
    </>
  );

  return (
    <Dialog
      id="record-rate-dialog"
      isOpen={isOpen}
      onClose={onClose}
      title={
        isEditMode
          ? t("currency.edit_rate_title", { from: fromCurrency, to: toCurrency })
          : t("currency.record_rate_title", { from: fromCurrency, to: toCurrency })
      }
      actions={actions}
    >
      <div className="flex flex-col gap-4 py-2">
        <div className="flex flex-col gap-1">
          <DateField
            id="record-rate-date"
            data-testid="record-rate-date"
            aria-invalid={dateHint ? true : undefined}
            aria-describedby={dateHint ? "record-rate-date-hint" : undefined}
            label={t("currency.form_date_label")}
            value={date}
            onChange={(e) => setDate(e.target.value)}
          />
          {dateHint && (
            <p
              id="record-rate-date-hint"
              aria-live="polite"
              data-testid="record-rate-date-hint"
              className="text-xs text-m3-error"
            >
              {dateHint}
            </p>
          )}
        </div>
        <div className="flex flex-col gap-1">
          <TextField
            id="record-rate-rate"
            data-testid="record-rate-rate"
            aria-invalid={rateHint ? true : undefined}
            aria-describedby={rateHint ? "record-rate-rate-hint" : undefined}
            type="text"
            inputMode="decimal"
            label={t("currency.form_rate_label", { from: fromCurrency, to: toCurrency })}
            value={rate}
            placeholder={t("currency.form_rate_placeholder")}
            onChange={(e) => setRate(e.target.value)}
          />
          {rateHint && (
            <p
              id="record-rate-rate-hint"
              aria-live="polite"
              data-testid="record-rate-rate-hint"
              className="text-xs text-m3-error"
            >
              {rateHint}
            </p>
          )}
        </div>
        {footError && (
          <p role="alert" data-testid="record-rate-error" className="text-sm text-m3-error">
            {footError}
          </p>
        )}
      </div>
    </Dialog>
  );
}

interface DeleteRateConfirmationProps {
  isOpen: boolean;
  rate: CurrencyRate;
  onClose: () => void;
  onSuccess: () => void;
}

/** FXR-053 — confirm-and-delete dialog for a single dated rate. */
export function DeleteRateConfirmation({
  isOpen,
  rate,
  onClose,
  onSuccess,
}: DeleteRateConfirmationProps) {
  const { t } = useTranslation();
  const [isSubmitting, setIsSubmitting] = useState(false);
  const [error, setError] = useState<I18nMessage | null>(null);

  const handleConfirm = useCallback(async () => {
    setIsSubmitting(true);
    setError(null);
    const result = await deleteCurrencyRate(rate.from_currency, rate.to_currency, rate.date);
    if (result.status === "ok") {
      onSuccess();
    } else {
      setError(currencyErrorToI18n(result.error));
    }
    setIsSubmitting(false);
  }, [rate.from_currency, rate.to_currency, rate.date, onSuccess]);

  const actions = (
    <>
      <Button
        variant="secondary"
        id="delete-rate-cancel"
        data-testid="delete-rate-cancel"
        onClick={onClose}
      >
        {t("action.cancel")}
      </Button>
      <Button
        type="button"
        variant="danger"
        id="delete-rate-confirm"
        data-testid="delete-rate-confirm"
        loading={isSubmitting}
        disabled={isSubmitting}
        onClick={() => void handleConfirm()}
      >
        {t("action.delete")}
      </Button>
    </>
  );

  return (
    <Dialog
      id="delete-rate-dialog"
      isOpen={isOpen}
      onClose={onClose}
      title={t("currency.delete_rate_title")}
      actions={actions}
    >
      <p className="text-m3-on-surface-variant">
        {t("currency.delete_rate_message", {
          from: rate.from_currency,
          to: rate.to_currency,
          date: rate.date,
        })}
      </p>
      {error && (
        <p role="alert" data-testid="delete-rate-error" className="mt-3 text-sm text-m3-error">
          {t(error.key, error.vars)}
        </p>
      )}
    </Dialog>
  );
}
