import { TriangleAlert } from "lucide-react";
import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { useAssetCreationRequest } from "@/lib/assetCreationRequest";
import { useAppStore } from "@/lib/store";
import { Button } from "@/ui/components/button/Button";
import { CalcField } from "@/ui/components/field/CalcField";
import { ComboboxField } from "@/ui/components/field/ComboboxField";
import { DateField } from "@/ui/components/field/DateField";
import { TextField } from "@/ui/components/field/TextField";
import { FormModal } from "@/ui/components/modal/FormModal";
import { FormProblem } from "@/ui/components/modal/FormProblem";
import { sortedByName } from "@/ui/format/choiceOptions";
import { todayIso } from "@/ui/format/date";
import { messageText } from "@/ui/format/i18n";
import { useOpenBalance } from "./useOpenBalance";

interface OpenBalanceModalProps {
  isOpen: boolean;
  onClose: () => void;
  accountId: string;
  accountName: string;
  /** Pre-selected asset ID. When empty, a combobox is shown so the user can pick an asset (TRX-042). */
  assetId: string;
  /** Display name for the pre-selected asset. Only used when assetId is non-empty. */
  assetName: string;
  onSubmitSuccess: () => void;
}

export function OpenBalanceModal({
  isOpen,
  onClose,
  accountId,
  accountName,
  assetId,
  assetName,
  onSubmitSuccess,
}: OpenBalanceModalProps) {
  const { t, i18n } = useTranslation();
  const assets = useAppStore((state) => state.assets);
  const accounts = useAppStore((state) => state.accounts);

  const {
    formData,
    error,
    isSubmitting,
    isFormValid,
    zeroCostWarning,
    fieldErrors,
    problemHint,
    handleChange,
    handleSubmit,
  } = useOpenBalance({ accountId, assetId, onSubmitSuccess });

  // WEB-010A / WEB-010B — a new asset is asked over this form, which takes the one created.
  const requestAsset = useAssetCreationRequest((state) => state.open);
  const createAsset = useCallback(
    (keyword: string) => requestAsset({ keyword, onCreated: (id) => handleChange("assetId", id) }),
    [requestAsset, handleChange],
  );

  const accountCurrency = accounts.find((a) => a.id === accountId)?.currency;
  const assetCurrency = assets.find((a) => a.id === formData.assetId)?.currency;
  const isForeign =
    accountCurrency !== undefined &&
    assetCurrency !== undefined &&
    assetCurrency !== accountCurrency;

  return (
    <FormModal
      id="open-balance-modal"
      isOpen={isOpen}
      onClose={onClose}
      title={t("open_balance.modal_title")}
      maxWidth="max-w-md"
    >
      <form id="ob-form" onSubmit={handleSubmit} className="flex flex-col gap-4">
        {/* Account (read-only, TRX-011) */}
        <TextField
          id="ob-account"
          label={t("transaction.form_account_label")}
          type="text"
          value={accountName}
          readOnly
          aria-readonly="true"
        />

        {/* Asset: read-only when pre-selected, combobox when opened from page header (TRX-042, #864's mock) */}
        {assetId ? (
          <TextField
            id="ob-asset-display"
            label={t("transaction.form_asset_label")}
            type="text"
            value={assetName}
            readOnly
            aria-readonly="true"
          />
        ) : (
          <ComboboxField
            id="ob-asset-select"
            label={t("transaction.form_asset_label")}
            // CSH-018/061 — Cash Assets are not eligible for OpeningBalance; suppress them.
            items={sortedByName(
              assets.filter((a) => !a.is_archived && a.class !== "Cash"),
              (a) => a.name,
              i18n.language,
            )}
            displayKey="name"
            idKey="id"
            value={formData.assetId}
            onChange={(id) => handleChange("assetId", id)}
            searchKeys={["name", "reference"]}
            placeholder={t("transaction.form_asset_placeholder")}
            onCreateNew={createAsset}
            createLabel={t("asset.create_new")}
            emptyLabel={(typed) =>
              typed
                ? t("open_balance.form_asset_no_match", { typed })
                : t("open_balance.form_asset_none")
            }
          />
        )}

        {/* Date — max=today enforces TRX-046 */}
        <DateField
          id="ob-date"
          label={t("transaction.form_date_label")}
          value={formData.date}
          onChange={(e) => handleChange("date", e.target.value)}
          max={todayIso()}
          required
          error={messageText(t, fieldErrors.date)}
        />

        {/* Quantity */}
        <CalcField
          id="ob-quantity"
          label={t("transaction.form_quantity_label")}
          value={formData.quantity}
          onValueChange={(v) => handleChange("quantity", v)}
          placeholder={t("open_balance.form_quantity_placeholder")}
          required
          error={messageText(t, fieldErrors.quantity)}
        />

        {/* Total Cost, in the account's currency (TRX-042) */}
        <CalcField
          id="ob-total-cost"
          label={`${t("open_balance.form_total_cost_label")}${accountCurrency ? ` (${accountCurrency})` : ""}`}
          value={formData.totalCost}
          onValueChange={(v) => handleChange("totalCost", v)}
          placeholder={t("open_balance.form_total_cost_placeholder")}
          required
          error={messageText(t, fieldErrors.totalCost)}
        />
        {zeroCostWarning && (
          <p id="ob-zero-cost-warning" className="flex items-start gap-2 text-sm text-m3-warning">
            <TriangleAlert size={16} className="mt-0.5 shrink-0" aria-hidden="true" />
            <span>{t("open_balance.zero_cost_warning")}</span>
          </p>
        )}

        {/* TRX-014 / TRX-047 — between two currencies, the rate that values the position */}
        {isForeign && (
          <div className="flex flex-col gap-1">
            <CalcField
              id="ob-exchange-rate"
              label={t("open_balance.form_rate_label", {
                from: assetCurrency,
                to: accountCurrency,
              })}
              value={formData.exchangeRate}
              onValueChange={(v) => handleChange("exchangeRate", v)}
              placeholder={t("transaction.form_exchange_rate_placeholder")}
              required
              error={messageText(t, fieldErrors.exchangeRate)}
            />
            <span className="text-xs text-m3-on-surface-variant">
              {t("open_balance.form_rate_use")}
            </span>
          </div>
        )}

        <div className="flex items-center justify-end gap-2 pt-2">
          {/* TRX-067 — why saving is not possible: beside the actions */}
          <FormProblem
            idPrefix="ob"
            error={messageText(t, error)}
            hint={messageText(t, problemHint)}
          />
          <Button
            id="ob-cancel"
            variant="secondary"
            type="button"
            onClick={onClose}
            disabled={isSubmitting}
          >
            {t("action.cancel")}
          </Button>
          <Button
            id="ob-submit"
            type="submit"
            form="ob-form"
            variant="primary"
            loading={isSubmitting}
            disabled={isSubmitting || !isFormValid}
          >
            {t("open_balance.action_submit")}
          </Button>
        </div>
      </form>
    </FormModal>
  );
}
