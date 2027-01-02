import { useCallback, useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { Transaction } from "@/bindings";
import { logger } from "@/lib/logger";
import { useAppStore } from "@/lib/store";
import { Button } from "@/ui/components/button/Button";
import { CalcField } from "@/ui/components/field/CalcField";
import { DateField } from "@/ui/components/field/DateField";
import { TextareaField } from "@/ui/components/field/TextareaField";
import { TextField } from "@/ui/components/field/TextField";
import { FormModal } from "@/ui/components/modal/FormModal";
import { FormProblem } from "@/ui/components/modal/FormProblem";
import { todayIso } from "@/ui/format/date";
import { messageText } from "@/ui/format/i18n";
import { EntryModeToggle } from "../shared/EntryModeToggle";
import { RecordPriceCheckbox } from "../shared/RecordPriceCheckbox";
import { useEditTransactionModal } from "./useEditTransactionModal";

interface EditTransactionModalProps {
  isOpen: boolean;
  onClose: () => void;
  /** Called only after a confirmed successful save (not on cancel). */
  onSuccess?: () => void;
  transaction: Transaction;
}

export function EditTransactionModal({
  isOpen,
  onClose,
  onSuccess,
  transaction,
}: EditTransactionModalProps) {
  const { t } = useTranslation();
  useEffect(() => {
    logger.info("[EditTransactionModal] mounted");
  }, []);

  const assets = useAppStore((state) => state.assets);
  // SEL-046 — the reference a sale's refusal for lack of units names.
  const referenceOf = useCallback(
    (assetId: string) => assets.find((a) => a.id === assetId)?.reference ?? "",
    [assets],
  );
  const accounts = useAppStore((state) => state.accounts);

  const {
    formData,
    totalAmountDisplay,
    error,
    askDeposit,
    isSubmitting,
    isFormValid,
    recordPrice,
    setRecordPrice,
    isTotalEntryEligible,
    isFraction,
    isTotalMode,
    entryMode,
    handleEntryModeChange,
    totalAmountInput,
    handleTotalAmountChange,
    fieldErrors,
    problemHint,
    unitPriceDisplay,
    handleChange,
    handleSubmit,
  } = useEditTransactionModal({
    transaction,
    referenceOf,
    onSubmitSuccess: onSuccess ?? onClose,
  });

  const isOpeningBalance = transaction.transaction_type === "OpeningBalance";
  const selectedAsset = assets.find((a) => a.id === transaction.asset_id);
  const selectedAccount = accounts.find((a) => a.id === transaction.account_id);
  // FRA-030 — a Fraction's rate (one) and fees (none) are not typed.
  const showExchangeRate =
    !isFraction &&
    (selectedAsset && selectedAccount ? selectedAsset.currency !== selectedAccount.currency : true);

  const footer = (
    <div className="flex items-center justify-end gap-2">
      {/* TRX-067 — why saving is not possible: beside the actions, always in view */}
      <FormProblem
        idPrefix="edit-trx"
        error={messageText(t, error)}
        remedy={
          askDeposit && {
            id: "edit-trx-deposit",
            label: t("transaction.purchase_record_deposit"),
            onClick: askDeposit,
          }
        }
        hint={messageText(t, problemHint)}
      />
      <Button id="edit-trx-cancel" variant="secondary" onClick={onClose} disabled={isSubmitting}>
        {t("action.cancel")}
      </Button>
      <Button
        id="edit-trx-save"
        type="submit"
        form="edit-transaction-form"
        variant="primary"
        loading={isSubmitting}
        disabled={isSubmitting || !isFormValid}
      >
        {t("action.save")}
      </Button>
    </div>
  );

  return (
    <>
      <FormModal
        id="edit-transaction-modal"
        isOpen={isOpen}
        onClose={onClose}
        title={t("transaction.edit_modal_title")}
        footer={footer}
        maxWidth="max-w-2xl"
      >
        <form id="edit-transaction-form" onSubmit={handleSubmit} className="flex flex-col gap-4">
          {/* A correction keeps the account and the asset: both are read only */}
          <div className="flex flex-col text-sm">
            <span id="edit-trx-asset" className="text-m3-on-surface">
              {selectedAsset?.name}
            </span>
            <span id="edit-trx-locked-note" className="text-xs text-m3-on-surface-variant">
              {t("transaction.edit_locked_note", {
                account: selectedAccount?.name ?? "",
                currency: selectedAccount?.currency ?? "",
              })}
            </span>
          </div>

          {/* Date — TRX-046: cap at today for OpeningBalance */}
          <DateField
            id="edit-trx-date"
            label={t("transaction.form_date_label")}
            value={formData.date}
            onChange={(e) => handleChange("date", e.target.value)}
            max={isOpeningBalance ? todayIso() : undefined}
            required
            error={messageText(t, fieldErrors.date)}
          />

          {/* Quantity + Unit Price (or Total Cost for OpeningBalance — TRX-051) */}
          <div className="grid grid-cols-2 gap-4">
            <CalcField
              id="edit-trx-quantity"
              label={t("transaction.form_quantity_label")}
              value={formData.quantity}
              onValueChange={(v) => handleChange("quantity", v)}
              placeholder={t("transaction.form_quantity_placeholder")}
              required
              error={messageText(t, fieldErrors.quantity)}
            />
            {isTotalMode ? (
              // TRX-061 / SEL-051 — derived from the typed total; the backend recomputes it
              <TextField
                id="edit-trx-unit-price"
                label={`${t("transaction.form_unit_price_label")}${selectedAsset ? ` (${selectedAsset.currency})` : ""}`}
                type="text"
                value={unitPriceDisplay}
                readOnly
                aria-readonly="true"
              />
            ) : (
              <CalcField
                id={isOpeningBalance ? "edit-trx-total-cost" : "edit-trx-unit-price"}
                label={
                  isOpeningBalance
                    ? `${t("open_balance.form_total_cost_label")}${selectedAccount ? ` (${selectedAccount.currency})` : ""}`
                    : `${t("transaction.form_unit_price_label")}${selectedAsset ? ` (${selectedAsset.currency})` : ""}`
                }
                value={formData.unitPrice}
                onValueChange={(v) => handleChange("unitPrice", v)}
                placeholder={t("transaction.form_unit_price_placeholder")}
                error={messageText(t, fieldErrors.unitPrice)}
                required
              />
            )}
          </div>

          {/* TRX-061 / SEL-051 — entry mode: type the unit price or the broker's all-in total */}
          {isTotalEntryEligible && !isFraction && (
            <EntryModeToggle
              idPrefix="edit-trx"
              value={entryMode}
              onChange={handleEntryModeChange}
            />
          )}

          {/* TRX-014 / TRX-051 — an opening balance's rate is required and never changes its cost */}
          {showExchangeRate && (
            <div className="flex flex-col gap-1">
              <CalcField
                id="edit-trx-exchange-rate"
                label={
                  isOpeningBalance
                    ? t("open_balance.form_rate_label", {
                        from: selectedAsset?.currency ?? "",
                        to: selectedAccount?.currency ?? "",
                      })
                    : t("transaction.form_exchange_rate_label")
                }
                value={formData.exchangeRate}
                onValueChange={(v) => handleChange("exchangeRate", v)}
                placeholder={t("transaction.form_exchange_rate_placeholder")}
                required={isOpeningBalance}
                error={messageText(t, fieldErrors.exchangeRate)}
              />
              {isOpeningBalance && (
                <span className="text-xs text-m3-on-surface-variant">
                  {t("open_balance.form_rate_use")}
                </span>
              )}
            </div>
          )}

          {/* Fees + Total Amount (fees hidden for OpeningBalance — TRX-051) */}
          {!isOpeningBalance && (
            <div className={`grid gap-4 ${isFraction ? "grid-cols-1" : "grid-cols-2"}`}>
              {!isFraction && (
                <CalcField
                  id="edit-trx-fees"
                  label={t("transaction.form_fees_label")}
                  value={formData.fees}
                  onValueChange={(v) => handleChange("fees", v)}
                  placeholder={t("transaction.form_fees_placeholder")}
                  error={messageText(t, fieldErrors.fees)}
                />
              )}
              {isTotalMode ? (
                // TRX-061 / SEL-051 — the typed all-in total is ground truth
                <CalcField
                  id="edit-trx-total"
                  label={t("transaction.form_total_amount_label")}
                  value={totalAmountInput}
                  onValueChange={handleTotalAmountChange}
                  placeholder={t("transaction.form_total_amount_placeholder")}
                  error={messageText(t, fieldErrors.total)}
                  required
                />
              ) : (
                <TextField
                  id="edit-trx-total"
                  label={t("transaction.form_total_amount_label")}
                  type="text"
                  value={totalAmountDisplay}
                  readOnly
                  aria-readonly="true"
                />
              )}
            </div>
          )}

          {/* Note — not shown for OpeningBalance (TRX-042) */}
          {!isOpeningBalance && (
            <TextareaField
              id="edit-trx-note"
              label={t("transaction.form_note_label")}
              rows={2}
              value={formData.note}
              onChange={(e) => handleChange("note", e.target.value)}
              placeholder={t("transaction.form_note_placeholder")}
            />
          )}

          {/* Auto-record price (MKT-051) — not applicable for OpeningBalance */}
          {!isOpeningBalance && (
            <RecordPriceCheckbox
              checked={recordPrice}
              onChange={setRecordPrice}
              date={formData.date}
            />
          )}
        </form>
      </FormModal>
    </>
  );
}
