import { useCallback, useEffect, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { openAccounts } from "@/lib/accountChoices";
import { useAssetCreationRequest } from "@/lib/assetCreationRequest";
import { logger } from "@/lib/logger";
import { useAppStore } from "@/lib/store";
import { Button } from "@/ui/components/button/Button";
import { CalcField } from "@/ui/components/field/CalcField";
import { ComboboxField } from "@/ui/components/field/ComboboxField";
import { DateField } from "@/ui/components/field/DateField";
import { SelectField } from "@/ui/components/field/SelectField";
import { TextareaField } from "@/ui/components/field/TextareaField";
import { TextField } from "@/ui/components/field/TextField";
import { FormModal } from "@/ui/components/modal/FormModal";
import { FormProblem } from "@/ui/components/modal/FormProblem";
import { sortedByName } from "@/ui/format/choiceOptions";
import { messageText } from "@/ui/format/i18n";
import { RecordPriceCheckbox } from "../shared/RecordPriceCheckbox";
import { useNonCashAssets } from "../shared/useNonCashAssets";
import { useAddTransaction } from "./useAddTransaction";

interface AddTransactionModalProps {
  isOpen: boolean;
  onClose: () => void;
  /** Pre-fill the asset (TRX-011). */
  prefillAssetId?: string;
  /** Pre-fill the account (TRX-011). */
  prefillAccountId?: string;
}

export function AddTransactionModal({
  isOpen,
  onClose,
  prefillAssetId,
  prefillAccountId,
}: AddTransactionModalProps) {
  const { t, i18n } = useTranslation();
  useEffect(() => {
    logger.info("[AddTransactionModal] mounted");
  }, []);

  // CSH-018 / TRX-064 — Cash Assets are managed via Deposit/Withdrawal flows; the core leaves them out.
  const assets = useNonCashAssets();
  const accounts = useAppStore((state) => state.accounts);

  const {
    formData,
    showExchangeRate,
    totalAmountDisplay,
    error,
    askDeposit,
    fieldErrors,
    problemHint,
    isSubmitting,
    isFormValid,
    recordPrice,
    setRecordPrice,
    handleChange,
    handleSubmit,
  } = useAddTransaction({
    prefillAssetId,
    prefillAccountId,
    onSubmitSuccess: onClose,
  });

  // WEB-010A / WEB-010B — a new asset is asked over this form, which takes the one created.
  const requestAsset = useAssetCreationRequest((state) => state.open);
  const createAsset = useCallback(
    (keyword: string) =>
      requestAsset({ keyword, onCreated: (assetId) => handleChange("assetId", assetId) }),
    [requestAsset, handleChange],
  );

  const selectedAsset = assets.find((a) => a.id === formData.assetId);

  const accountOptions = sortedByName(openAccounts(accounts), (a) => a.name, i18n.language).map(
    (a) => ({
      label: a.name,
      value: a.id,
    }),
  );

  const footer = (
    <div className="flex items-center justify-end gap-2">
      {/* TRX-067 — why saving is not possible: beside the actions, always in view */}
      <FormProblem
        idPrefix="trx"
        error={messageText(t, error)}
        remedy={
          askDeposit && {
            id: "trx-deposit",
            label: t("transaction.purchase_record_deposit"),
            onClick: askDeposit,
          }
        }
        hint={messageText(t, problemHint)}
      />
      <Button id="trx-cancel" variant="secondary" onClick={onClose} disabled={isSubmitting}>
        {t("action.cancel")}
      </Button>
      <Button
        id="trx-save"
        type="submit"
        form="add-transaction-form"
        variant="primary"
        loading={isSubmitting}
        disabled={isSubmitting || !isFormValid}
      >
        {t("action.add")}
      </Button>
    </div>
  );

  // F34 — the picker's entries by name.
  const sortedAssets = useMemo(
    () => sortedByName(assets, (a) => a.name, i18n.language),
    [assets, i18n.language],
  );

  return (
    <>
      <FormModal
        id="add-transaction-modal"
        isOpen={isOpen}
        onClose={onClose}
        title={t("transaction.add_modal_title")}
        footer={footer}
        maxWidth="max-w-2xl"
      >
        <form id="add-transaction-form" onSubmit={handleSubmit} className="flex flex-col gap-4">
          {/* Account */}
          <SelectField
            id="trx-account"
            label={t("transaction.form_account_label")}
            value={formData.accountId}
            onChange={(e) => handleChange("accountId", e.target.value)}
            options={[{ label: `— ${t("action.select")} —`, value: "" }, ...accountOptions]}
            error={messageText(t, fieldErrors.account)}
            required
          />

          {/* Asset */}
          <ComboboxField
            id="trx-asset"
            label={`${t("transaction.form_asset_label")} *`}
            items={sortedAssets}
            displayKey="name"
            idKey="id"
            value={formData.assetId}
            onChange={(id) => handleChange("assetId", id)}
            error={messageText(t, fieldErrors.asset)}
            searchKeys={["name", "reference"]}
            placeholder={t("transaction.form_asset_placeholder")}
            onCreateNew={createAsset}
            createLabel={t("asset.create_new")}
            emptyLabel={(typed) =>
              typed
                ? t("transaction.form_asset_no_match", { typed })
                : t("transaction.form_asset_none")
            }
          />

          {/* Date */}
          <DateField
            id="trx-date"
            label={t("transaction.form_date_label")}
            value={formData.date}
            onChange={(e) => handleChange("date", e.target.value)}
            required
            error={messageText(t, fieldErrors.date)}
          />

          {/* Quantity + Unit Price side by side */}
          <div className="grid grid-cols-2 gap-4">
            <CalcField
              id="trx-quantity"
              label={t("transaction.form_quantity_label")}
              value={formData.quantity}
              onValueChange={(v) => handleChange("quantity", v)}
              placeholder={t("transaction.form_quantity_placeholder")}
              required
              error={messageText(t, fieldErrors.quantity)}
            />
            <CalcField
              id="trx-unit-price"
              label={`${t("transaction.form_unit_price_label")}${selectedAsset ? ` (${selectedAsset.currency})` : ""}`}
              value={formData.unitPrice}
              onValueChange={(v) => handleChange("unitPrice", v)}
              placeholder={t("transaction.form_unit_price_placeholder")}
              required
              error={messageText(t, fieldErrors.unitPrice)}
            />
          </div>

          {/* Exchange Rate (hidden when asset currency = account currency) */}
          {showExchangeRate && (
            <CalcField
              id="trx-exchange-rate"
              label={t("transaction.form_exchange_rate_label")}
              value={formData.exchangeRate}
              onValueChange={(v) => handleChange("exchangeRate", v)}
              placeholder={t("transaction.form_exchange_rate_placeholder")}
              error={messageText(t, fieldErrors.exchangeRate)}
            />
          )}

          {/* Fees + Total Amount side by side */}
          <div className="grid grid-cols-2 gap-4">
            <CalcField
              id="trx-fees"
              label={t("transaction.form_fees_label")}
              value={formData.fees}
              onValueChange={(v) => handleChange("fees", v)}
              placeholder={t("transaction.form_fees_placeholder")}
              error={messageText(t, fieldErrors.fees)}
            />
            <TextField
              id="trx-total"
              label={t("transaction.form_total_amount_label")}
              type="text"
              value={totalAmountDisplay}
              readOnly
              aria-readonly="true"
            />
          </div>

          {/* Note */}
          <TextareaField
            id="trx-note"
            label={t("transaction.form_note_label")}
            rows={2}
            value={formData.note}
            onChange={(e) => handleChange("note", e.target.value)}
            placeholder={t("transaction.form_note_placeholder")}
          />

          {/* Auto-record price (MKT-051) */}
          <RecordPriceCheckbox
            checked={recordPrice}
            onChange={setRecordPrice}
            date={formData.date}
          />
        </form>
      </FormModal>
    </>
  );
}
