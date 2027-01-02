import { useEffect, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { decimalToMicro } from "@/lib/microUnits";
import { formatAmount, formatRate } from "@/lib/shownFigures";
import { Button } from "@/ui/components/button/Button";
import { CalcField } from "@/ui/components/field/CalcField";
import { DateField } from "@/ui/components/field/DateField";
import { SelectField } from "@/ui/components/field/SelectField";
import { TextareaField } from "@/ui/components/field/TextareaField";
import { FormModal } from "@/ui/components/modal/FormModal";
import { sortedByName } from "@/ui/format/choiceOptions";
import { formatIsoDateNumeric } from "@/ui/format/date";
import type { CashTransferTarget, TransferDestination } from "../shared/types";
import { type CashTransferEditMode, useCashTransfer } from "./useCashTransfer";

interface CashTransferModalProps {
  isOpen: boolean;
  onClose: () => void;
  /** The sending account. */
  accountId: string;
  /** The cash moved and its account. */
  target: CashTransferTarget;
  /** The portfolio's other accounts. */
  destinations: TransferDestination[];
  onSubmitSuccess: () => void;
  /** Present when correcting a cash transfer from a journal (TRF-074). */
  editMode?: CashTransferEditMode;
}

/**
 * #619 (window.md § cash-transfer-form) — the form of a cash transfer to another account,
 * opened from the Cash row and, to correct one, from either of its sides in a journal. What
 * the receiving account gets and every refusal come from the core's preview (TRF-072B).
 */
export function CashTransferModal({
  isOpen,
  onClose,
  accountId,
  target,
  destinations,
  onSubmitSuccess,
  editMode,
}: CashTransferModalProps) {
  const { t, i18n } = useTranslation();

  useEffect(() => {
    logger.info("[CashTransferModal] mounted");
  }, []);

  const {
    formData,
    destination,
    betweenCurrencies,
    storedRate,
    preview,
    amountError,
    error,
    isSubmitting,
    isFormValid,
    handleChange,
    handleSubmit,
  } = useCashTransfer({
    accountId,
    accountCurrency: target.accountCurrency,
    destinations,
    onSubmitSuccess,
    editMode,
  });

  // None chosen by default: an empty first choice until one is picked.
  const accountOptions = useMemo(
    () => [
      ...(formData.toAccountId === "" ? [{ label: "", value: "" }] : []),
      ...sortedByName(destinations, (d) => d.name, i18n.language).map((d) => ({
        label: t("transfer.account_option", { name: d.name, currency: d.currency }),
        value: d.id,
      })),
    ],
    [destinations, formData.toAccountId, t, i18n.language],
  );

  const rateDate = formatIsoDateNumeric(formData.date, i18n.language);
  const amount = formatAmount(decimalToMicro(formData.amount));

  const footer = (
    <div className="flex items-center justify-end gap-2">
      <Button
        id="cash-transfer-cancel"
        variant="secondary"
        onClick={onClose}
        disabled={isSubmitting}
      >
        {t("action.cancel")}
      </Button>
      <Button
        type="submit"
        form="cash-transfer-form"
        id="cash-transfer-submit"
        variant="primary"
        loading={isSubmitting}
        disabled={isSubmitting || !isFormValid}
      >
        {t("transfer.action_record")}
      </Button>
    </div>
  );

  return (
    <FormModal
      id="cash-transfer-modal"
      isOpen={isOpen}
      onClose={onClose}
      title={t("cash_transfer.modal_title")}
      footer={footer}
      maxWidth="max-w-2xl"
    >
      <form id="cash-transfer-form" onSubmit={handleSubmit} className="flex flex-col gap-4">
        {/* The cash held today and its account */}
        <p id="cash-transfer-holding" className="text-sm text-m3-on-surface">
          <span className="font-semibold">{t("asset.class.Cash")}</span>
          {" · "}
          {t("cash_transfer.held_line", {
            amount: formatAmount(decimalToMicro(target.heldCash)),
            currency: target.accountCurrency,
            account: target.accountName,
          })}
        </p>

        <DateField
          id="cash-transfer-date"
          label={t("transaction.form_date_label")}
          value={formData.date}
          onChange={(e) => handleChange("date", e.target.value)}
          required
        />

        <SelectField
          id="cash-transfer-to-account"
          label={t("transfer.form_to_label")}
          value={formData.toAccountId}
          onChange={(e) => handleChange("toAccountId", e.target.value)}
          options={accountOptions}
          disabled={!!editMode}
          required
        />

        <CalcField
          id="cash-transfer-amount"
          label={t("cash_transfer.form_amount_label", { currency: target.accountCurrency })}
          value={formData.amount}
          onValueChange={(v) => handleChange("amount", v)}
          error={amountError ? t(amountError.key, amountError.vars) : undefined}
          required
        />

        {/* Between currencies, the rate the core would take, typed over at will (TRF-072) */}
        {betweenCurrencies && destination && (
          <div className="flex flex-col gap-1">
            <CalcField
              id="cash-transfer-rate"
              label={t("transfer.form_rate_label", {
                from: target.accountCurrency,
                to: destination.currency,
              })}
              value={formData.rate}
              onValueChange={(v) => handleChange("rate", v)}
              required
            />
            {(storedRate === "stored" || storedRate === "none") && (
              <p id="cash-transfer-rate-hint" className="text-xs text-m3-on-surface-variant">
                {t(storedRate === "stored" ? "transfer.rate_stored" : "transfer.rate_none", {
                  date: rateDate,
                })}
              </p>
            )}
          </div>
        )}

        {/* TRF-072B — what moves, as the core previews it */}
        {preview !== null && destination !== null && (
          <p id="cash-transfer-summary" className="text-sm text-m3-on-surface">
            {betweenCurrencies
              ? t("cash_transfer.summary_converted", {
                  amount,
                  currency: target.accountCurrency,
                  from: target.accountName,
                  to: destination.name,
                  received: formatAmount(preview.amount_received_micros),
                  to_currency: destination.currency,
                  rate: formatRate(preview.exchange_rate),
                })
              : t("cash_transfer.summary", {
                  amount,
                  currency: target.accountCurrency,
                  from: target.accountName,
                  to: destination.name,
                })}
          </p>
        )}

        <TextareaField
          id="cash-transfer-note"
          label={t("transaction.form_note_label")}
          rows={2}
          value={formData.note}
          onChange={(e) => handleChange("note", e.target.value)}
          placeholder={t("transaction.form_note_placeholder")}
        />

        {error && (
          <p id="cash-transfer-error" role="alert" className="text-sm text-m3-error">
            {t(error.key, error.vars)}
          </p>
        )}
      </form>
    </FormModal>
  );
}
