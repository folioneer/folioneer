import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { Button } from "@/ui/components/button/Button";
import { CalcField } from "@/ui/components/field/CalcField";
import { DateField } from "@/ui/components/field/DateField";
import { TextareaField } from "@/ui/components/field/TextareaField";
import { TextField } from "@/ui/components/field/TextField";
import { FormModal } from "@/ui/components/modal/FormModal";
import { FormProblem } from "@/ui/components/modal/FormProblem";
import { messageText } from "@/ui/format/i18n";
import { PaymentCurrencyToggle } from "../shared/PaymentCurrencyToggle";
import type { EditedReturnOfCapital } from "./presenter";
import { useEditReturnOfCapital } from "./useEditReturnOfCapital";

interface EditReturnOfCapitalModalProps {
  onClose: () => void;
  returnOfCapital: EditedReturnOfCapital;
  /** Shown as the read-only line: neither can change (ROC-030). */
  accountName: string;
  accountCurrency: string;
  assetName: string;
  assetCurrency: string;
  onSubmitSuccess: () => void;
}

/**
 * #554's mock — corrects a recorded return of capital: its date, its total received, its
 * exchange rate when that total is in another currency than the account's, and its note.
 */
export function EditReturnOfCapitalModal({
  onClose,
  returnOfCapital,
  accountName,
  accountCurrency,
  assetName,
  assetCurrency,
  onSubmitSuccess,
}: EditReturnOfCapitalModalProps) {
  const { t } = useTranslation();

  useEffect(() => {
    logger.info("[EditReturnOfCapitalModal] mounted");
  }, []);

  const {
    formData,
    showCurrencyChoice,
    showExchangeRate,
    amountCurrency,
    amountInAccountCurrency,
    setAmountInAccountCurrency,
    totalDisplay,
    fieldErrors,
    problemHint,
    error,
    isSubmitting,
    isFormValid,
    handleChange,
    handleSubmit,
  } = useEditReturnOfCapital({ returnOfCapital, assetCurrency, accountCurrency, onSubmitSuccess });

  const footer = (
    <div className="flex items-center justify-end gap-2">
      <FormProblem
        idPrefix="edit-return-of-capital"
        error={messageText(t, error)}
        hint={messageText(t, problemHint)}
      />
      <Button
        id="edit-return-of-capital-cancel"
        variant="secondary"
        onClick={onClose}
        disabled={isSubmitting}
      >
        {t("action.cancel")}
      </Button>
      <Button
        id="edit-return-of-capital-save"
        type="submit"
        form="edit-return-of-capital-form"
        variant="primary"
        loading={isSubmitting}
        disabled={isSubmitting || !isFormValid}
      >
        {t("action.save")}
      </Button>
    </div>
  );

  return (
    <FormModal
      id="edit-return-of-capital-modal"
      isOpen
      onClose={onClose}
      title={t("return_of_capital.edit_modal_title")}
      footer={footer}
      maxWidth="max-w-2xl"
    >
      <form
        id="edit-return-of-capital-form"
        onSubmit={handleSubmit}
        className="flex flex-col gap-4"
      >
        <div className="flex flex-col text-sm">
          <span id="edit-return-of-capital-asset" className="text-m3-on-surface">
            {assetName}
          </span>
          <span
            id="edit-return-of-capital-locked-note"
            className="text-xs text-m3-on-surface-variant"
          >
            {t("return_of_capital.edit_locked_note", {
              account: accountName,
              currency: accountCurrency,
            })}
          </span>
        </div>

        <DateField
          id="edit-return-of-capital-date"
          label={t("transaction.form_date_label")}
          value={formData.date}
          onChange={(event) => handleChange("date", event.target.value)}
          required
          error={messageText(t, fieldErrors.date)}
        />

        {/* ROC-010 — asked only when the two currencies differ */}
        {showCurrencyChoice && (
          <PaymentCurrencyToggle
            id="edit-return-of-capital-currency"
            label={t("return_of_capital.form_currency_label")}
            assetLabel={t("return_of_capital.form_currency_asset", { currency: assetCurrency })}
            accountLabel={t("return_of_capital.form_currency_account", {
              currency: accountCurrency,
            })}
            inAccountCurrency={amountInAccountCurrency}
            onChange={setAmountInAccountCurrency}
          />
        )}

        <div className={showExchangeRate ? "grid grid-cols-2 gap-4" : ""}>
          <CalcField
            id="edit-return-of-capital-amount"
            label={`${t("return_of_capital.form_amount_label")} (${amountCurrency})`}
            value={formData.amount}
            onValueChange={(value) => handleChange("amount", value)}
            placeholder={t("return_of_capital.form_amount_placeholder")}
            required
            error={messageText(t, fieldErrors.quantity)}
          />
          {showExchangeRate && (
            <CalcField
              id="edit-return-of-capital-exchange-rate"
              label={`${t("transaction.form_exchange_rate_label")} (${assetCurrency} → ${accountCurrency})`}
              value={formData.exchangeRate}
              onValueChange={(value) => handleChange("exchangeRate", value)}
              placeholder={t("transaction.form_exchange_rate_placeholder")}
              required
              error={messageText(t, fieldErrors.exchangeRate)}
            />
          )}
        </div>

        {/* TRX-062 — the cash credited is the core's, shown as it would be recorded */}
        <TextField
          id="edit-return-of-capital-total"
          label={t("return_of_capital.edit_total_label")}
          type="text"
          value={totalDisplay === null ? "—" : `${totalDisplay} ${accountCurrency}`}
          readOnly
          aria-readonly="true"
        />

        <TextareaField
          id="edit-return-of-capital-note"
          label={t("transaction.form_note_label")}
          rows={2}
          value={formData.note}
          onChange={(event) => handleChange("note", event.target.value)}
          placeholder={t("transaction.form_note_placeholder")}
        />
      </form>
    </FormModal>
  );
}
