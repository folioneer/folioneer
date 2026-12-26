import { useEffect, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { Button } from "@/ui/components/button/Button";
import { CalcField } from "@/ui/components/field/CalcField";
import { ComboboxField } from "@/ui/components/field/ComboboxField";
import { DateField } from "@/ui/components/field/DateField";
import { TextareaField } from "@/ui/components/field/TextareaField";
import { FormModal } from "@/ui/components/modal/FormModal";
import { sortedByName } from "@/ui/format/choiceOptions";
import { PaymentCurrencyToggle } from "../shared/PaymentCurrencyToggle";
import type { PayingAsset } from "../shared/types";
import { useReturnOfCapital } from "./useReturnOfCapital";

interface ReturnOfCapitalModalProps {
  onClose: () => void;
  accountId: string;
  accountCurrency: string;
  /** The positions held, then the closed ones: it is judged on its date (ROC-011). */
  heldAssets: PayingAsset[];
  onSubmitSuccess: () => void;
  /** Refreshes only, for "Record & add another": the form stays open. */
  onRecorded: () => void;
}

/** #554's mock — records a return of capital, the asset that paid it chosen inside. */
export function ReturnOfCapitalModal({
  onClose,
  accountId,
  accountCurrency,
  heldAssets,
  onSubmitSuccess,
  onRecorded,
}: ReturnOfCapitalModalProps) {
  const { t, i18n } = useTranslation();

  useEffect(() => {
    logger.info("[ReturnOfCapitalModal] mounted");
  }, []);

  const {
    formData,
    error,
    isSubmitting,
    isFormValid,
    showExchangeRate,
    showCurrencyChoice,
    amountInAccountCurrency,
    setAmountInAccountCurrency,
    amountCurrency,
    handleChange,
    handleSubmit,
    handleAddAnother,
  } = useReturnOfCapital({ accountId, accountCurrency, heldAssets, onSubmitSuccess, onRecorded });

  const footer = (
    <div className="flex items-center justify-end gap-2">
      <Button
        id="return-of-capital-cancel"
        variant="secondary"
        onClick={onClose}
        disabled={isSubmitting}
      >
        {t("action.cancel")}
      </Button>
      <Button
        id="return-of-capital-add-another"
        type="button"
        variant="secondary"
        onClick={handleAddAnother}
        loading={isSubmitting}
        disabled={isSubmitting || !isFormValid}
      >
        {t("return_of_capital.action_record_and_add_another")}
      </Button>
      <Button
        id="return-of-capital-record"
        type="submit"
        form="return-of-capital-form"
        variant="primary"
        loading={isSubmitting}
        disabled={isSubmitting || !isFormValid}
      >
        {t("return_of_capital.action_record")}
      </Button>
    </div>
  );

  const assetCurrency = heldAssets.find((a) => a.assetId === formData.assetId)?.assetCurrency;

  // F34 — the picker's entries by name.
  const sortedAssets = useMemo(
    () => sortedByName(heldAssets, (asset) => asset.assetName, i18n.language),
    [heldAssets, i18n.language],
  );

  return (
    <FormModal
      id="return-of-capital-modal"
      isOpen
      onClose={onClose}
      title={t("return_of_capital.modal_title")}
      footer={footer}
      maxWidth="max-w-2xl"
    >
      <form id="return-of-capital-form" onSubmit={handleSubmit} className="flex flex-col gap-4">
        <p id="return-of-capital-explanation" className="text-sm text-m3-on-surface-variant">
          {t("return_of_capital.form_explanation")}
        </p>

        <ComboboxField
          id="return-of-capital-asset"
          label={t("return_of_capital.form_asset_label")}
          items={sortedAssets}
          displayKey="assetName"
          idKey="assetId"
          value={formData.assetId}
          onChange={(id) => handleChange("assetId", id)}
          searchKeys={["assetName"]}
          placeholder={t("return_of_capital.form_select_asset")}
        />

        <DateField
          id="return-of-capital-date"
          label={t("transaction.form_date_label")}
          value={formData.date}
          onChange={(event) => handleChange("date", event.target.value)}
          required
        />

        {/* ROC-010 — asked only when the two currencies differ */}
        {showCurrencyChoice && (
          <PaymentCurrencyToggle
            id="return-of-capital-currency"
            label={t("return_of_capital.form_currency_label")}
            assetLabel={t("return_of_capital.form_currency_asset", { currency: assetCurrency })}
            accountLabel={t("return_of_capital.form_currency_account", {
              currency: accountCurrency,
            })}
            inAccountCurrency={amountInAccountCurrency}
            onChange={setAmountInAccountCurrency}
          />
        )}

        <CalcField
          id="return-of-capital-amount"
          label={`${t("return_of_capital.form_amount_label")} (${amountCurrency})`}
          value={formData.amount}
          onValueChange={(value) => handleChange("amount", value)}
          placeholder={t("return_of_capital.form_amount_placeholder")}
          required
        />

        {showExchangeRate && (
          <CalcField
            id="return-of-capital-exchange-rate"
            label={t("transaction.form_exchange_rate_label")}
            value={formData.exchangeRate}
            onValueChange={(value) => handleChange("exchangeRate", value)}
            placeholder={t("transaction.form_exchange_rate_placeholder")}
          />
        )}

        <TextareaField
          id="return-of-capital-note"
          label={t("transaction.form_note_label")}
          rows={2}
          value={formData.note}
          onChange={(event) => handleChange("note", event.target.value)}
          placeholder={t("transaction.form_note_placeholder")}
        />

        {error && (
          <p id="return-of-capital-error" role="alert" className="text-sm text-m3-error">
            {t(error.key, error.vars)}
          </p>
        )}
      </form>
    </FormModal>
  );
}
