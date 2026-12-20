import { useEffect, useMemo } from "react";
import { useTranslation } from "react-i18next";
import type { Transaction } from "@/bindings";
import { logger } from "@/lib/logger";
import { Button } from "@/ui/components/button/Button";
import { CalcField } from "@/ui/components/field/CalcField";
import { DateField } from "@/ui/components/field/DateField";
import { TextareaField } from "@/ui/components/field/TextareaField";
import { TextField } from "@/ui/components/field/TextField";
import { FormModal } from "@/ui/components/modal/FormModal";
import { useAccountFee } from "./useAccountFee";

interface AccountFeeModalProps {
  isOpen: boolean;
  onClose: () => void;
  accountId: string;
  accountName: string;
  accountCurrency: string;
  /** When present, the modal edits this existing Account Fee (AFE-030) instead of recording a new one. */
  editTransaction?: Transaction | null;
  onSubmitSuccess: () => void;
}

export function AccountFeeModal({
  isOpen,
  onClose,
  accountId,
  accountName,
  accountCurrency,
  editTransaction,
  onSubmitSuccess,
}: AccountFeeModalProps) {
  const { t } = useTranslation();
  const isEdit = editTransaction != null;

  useEffect(() => {
    logger.info("[AccountFeeModal] mounted");
  }, []);

  const { formData, error, isSubmitting, isFormValid, handleChange, handleSubmit } = useAccountFee({
    accountId,
    editTransaction,
    onSubmitSuccess,
  });

  const footer = useMemo(
    () => (
      <div className="flex items-center justify-end gap-2">
        <Button
          id="account-fee-cancel"
          variant="secondary"
          onClick={onClose}
          disabled={isSubmitting}
        >
          {t("action.cancel")}
        </Button>
        <Button
          id="account-fee-submit"
          type="submit"
          form="account-fee-form"
          variant="primary"
          loading={isSubmitting}
          disabled={isSubmitting || !isFormValid}
        >
          {t(isEdit ? "action.save" : "account_fee.action_record")}
        </Button>
      </div>
    ),
    [isSubmitting, isFormValid, isEdit, t, onClose],
  );

  return (
    <FormModal
      id="account-fee-modal"
      isOpen={isOpen}
      onClose={onClose}
      title={t(isEdit ? "account_fee.edit_modal_title" : "account_fee.modal_title")}
      footer={footer}
      maxWidth="max-w-2xl"
    >
      <form id="account-fee-form" onSubmit={handleSubmit} className="flex flex-col gap-4">
        <TextField
          id="account-fee-account"
          label={t("transaction.form_account_label")}
          type="text"
          value={accountName}
          readOnly
          aria-readonly="true"
        />

        <DateField
          id="account-fee-date"
          label={t("transaction.form_date_label")}
          value={formData.date}
          onChange={(e) => handleChange("date", e.target.value)}
          required
        />

        <CalcField
          id="account-fee-amount"
          label={`${t("cash.form_amount_label")} (${accountCurrency})`}
          value={formData.amount}
          onValueChange={(v) => handleChange("amount", v)}
          placeholder={t("cash.form_amount_placeholder")}
          required
        />

        <TextareaField
          id="account-fee-note"
          label={t("transaction.form_note_label")}
          rows={2}
          value={formData.note}
          onChange={(e) => handleChange("note", e.target.value)}
          placeholder={t("account_fee.form_note_placeholder")}
        />

        {error && (
          <p role="alert" className="text-sm text-m3-error">
            {t(error.key, error.vars)}
          </p>
        )}
      </form>
    </FormModal>
  );
}
