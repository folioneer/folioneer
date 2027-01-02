import { useNavigate, useSearch } from "@tanstack/react-router";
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
import { FormProblem } from "@/ui/components/modal/FormProblem";
import { sortedByName } from "@/ui/format/choiceOptions";
import { messageText } from "@/ui/format/i18n";
import { useAddTransaction } from "../add_transaction/useAddTransaction";
import { useNonCashAssets } from "../shared/useNonCashAssets";

export function AddTransactionPage() {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  const { prefillAssetId, prefillAccountId } = useSearch({
    from: "/transactions/new",
  });

  useEffect(() => {
    logger.info("[AddTransactionPage] mounted");
  }, []);

  // TRX-064 / CSH-018 — a purchase is recorded on any asset but cash: the core's list.
  const assets = useNonCashAssets();
  const accounts = useAppStore((s) => s.accounts);

  const handleBack = useCallback(() => {
    if (prefillAccountId) {
      navigate({
        to: "/accounts/$accountId",
        params: { accountId: prefillAccountId },
      });
    } else {
      navigate({ to: "/assets" });
    }
  }, [navigate, prefillAccountId]);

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
    handleChange,
    handleSubmit,
  } = useAddTransaction({
    prefillAssetId,
    prefillAccountId,
    onSubmitSuccess: handleBack,
  });

  // The asset chosen is named from the store until the core's list arrives, so a purchase
  // opened on a holding shows its asset at once.
  const knownAssets = useAppStore((s) => s.assets);
  const selectedAsset =
    assets.find((a) => a.id === formData.assetId) ??
    knownAssets.find((a) => a.id === formData.assetId);
  const selectedAccount = accounts.find((a) => a.id === formData.accountId);

  const accountOptions = sortedByName(openAccounts(accounts), (a) => a.name, i18n.language).map(
    (a) => ({
      label: a.name,
      value: a.id,
    }),
  );

  // WEB-010A / WEB-010B — a new asset is asked over this form, which takes the one created.
  const requestAsset = useAssetCreationRequest((state) => state.open);
  const createAsset = useCallback(
    (keyword: string) =>
      requestAsset({ keyword, onCreated: (assetId) => handleChange("assetId", assetId) }),
    [requestAsset, handleChange],
  );

  // F34 — the picker's entries by name.
  const sortedAssets = useMemo(
    () => sortedByName(assets, (a) => a.name, i18n.language),
    [assets, i18n.language],
  );

  return (
    <div className="flex h-full flex-col gap-4 overflow-hidden py-2 px-2">
      <div className="flex-1 flex flex-col min-w-0 bg-m3-surface-container rounded-[28px] shadow-elevation-1 overflow-hidden">
        {/* Form */}
        <div className="flex-1 overflow-auto px-6 py-6">
          <form
            id="add-transaction-form"
            onSubmit={handleSubmit}
            className="flex flex-col gap-4 max-w-2xl"
          >
            {/* Account — locked if prefillAccountId provided */}
            {prefillAccountId ? (
              <TextField
                id="trx-account"
                label={t("transaction.form_account_label")}
                value={selectedAccount?.name ?? prefillAccountId}
                readOnly
                aria-readonly="true"
              />
            ) : (
              <SelectField
                id="trx-account"
                label={t("transaction.form_account_label")}
                value={formData.accountId}
                onChange={(e) => handleChange("accountId", e.target.value)}
                options={[{ label: `— ${t("action.select")} —`, value: "" }, ...accountOptions]}
                error={messageText(t, fieldErrors.account)}
                required
              />
            )}

            {/* Asset — locked if prefillAssetId provided */}
            {prefillAssetId ? (
              <TextField
                id="trx-asset"
                label={t("transaction.form_asset_label")}
                value={selectedAsset?.name ?? prefillAssetId}
                readOnly
                aria-readonly="true"
              />
            ) : (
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
            )}

            {/* Date */}
            <DateField
              id="trx-date"
              label={t("transaction.form_date_label")}
              value={formData.date}
              onChange={(e) => handleChange("date", e.target.value)}
              required
              error={messageText(t, fieldErrors.date)}
            />

            {/* Quantity + Unit Price */}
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

            {/* Exchange Rate */}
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

            {/* Fees + Total */}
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
          </form>
        </div>

        {/* Footer actions */}
        <div className="px-6 py-4 bg-m3-surface-container-high flex items-center justify-end gap-2">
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
          <Button
            id="trx-page-cancel"
            variant="secondary"
            onClick={handleBack}
            disabled={isSubmitting}
          >
            {t("action.cancel")}
          </Button>
          <Button
            id="trx-page-save"
            type="submit"
            form="add-transaction-form"
            variant="primary"
            loading={isSubmitting}
            disabled={isSubmitting || !isFormValid}
          >
            {t("action.add")}
          </Button>
        </div>
      </div>
    </div>
  );
}
