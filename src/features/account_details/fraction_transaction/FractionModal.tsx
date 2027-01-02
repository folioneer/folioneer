import { useEffect, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { quoting } from "@/lib/shownFigures";
import { Button } from "@/ui/components/button/Button";
import { SelectField } from "@/ui/components/field/SelectField";
import { TextareaField } from "@/ui/components/field/TextareaField";
import { FormModal } from "@/ui/components/modal/FormModal";
import { Quantity } from "@/ui/components/quantity/Quantity";
import { FractionFigures } from "../shared/fraction/FractionFigures";
import {
  fractionHeldMessage,
  fractionOperationLabel,
  fractionSoldMessage,
} from "../shared/fractionMessages";
import type { FractionTarget } from "../shared/types";
import { useFractionTransaction } from "./useFractionTransaction";

interface FractionModalProps {
  isOpen: boolean;
  onClose: () => void;
  accountId: string;
  /** The holding the fraction is sold from. */
  target: FractionTarget;
  /** The account's currency: the cash's. */
  accountCurrency: string;
  onSubmitSuccess: () => void;
}

/**
 * FRA-010 / FRA-013A — a fraction sold for cash, recorded on its own from its holding's row:
 * its figures, the operation it belongs to among those the core offers, the core's summary
 * (FRA-025A) and a note.
 */
export function FractionModal({
  isOpen,
  onClose,
  accountId,
  target,
  accountCurrency,
  onSubmitSuccess,
}: FractionModalProps) {
  const { t, i18n } = useTranslation();

  useEffect(() => {
    logger.info("[FractionModal] mounted");
  }, []);

  const {
    formData,
    operations,
    preview,
    error,
    isSubmitting,
    isFormValid,
    handleChange,
    handleSubmit,
  } = useFractionTransaction({ accountId, target, onSubmitSuccess });

  const operationOptions = useMemo(
    () => [
      { value: "", label: t("fraction.operation_none") },
      ...operations.map((operation) => {
        const label = fractionOperationLabel(operation, i18n.language);
        return { value: operation.id, label: t(label.key, label.vars) };
      }),
    ],
    [operations, t, i18n.language],
  );

  const summary = useMemo(() => {
    if (!preview) return null;
    const held = fractionHeldMessage(preview, target.assetName);
    return {
      sold: quoting((quantity) => {
        const sold = fractionSoldMessage(
          preview,
          target.assetName,
          accountCurrency,
          i18n.language,
          quantity,
        );
        return t(sold.key, sold.vars);
      }),
      held: t(held.key, held.vars),
    };
  }, [preview, target.assetName, accountCurrency, i18n.language, t]);

  const footer = useMemo(
    () => (
      <div className="flex items-center justify-end gap-2">
        <Button
          id="fraction-trx-cancel"
          variant="secondary"
          onClick={onClose}
          disabled={isSubmitting}
        >
          {t("action.cancel")}
        </Button>
        <Button
          type="submit"
          form="fraction-trx-form"
          id="fraction-trx-submit"
          variant="primary"
          loading={isSubmitting}
          disabled={isSubmitting || !isFormValid}
        >
          {t("fraction.action_record")}
        </Button>
      </div>
    ),
    [isSubmitting, isFormValid, t, onClose],
  );

  return (
    <FormModal
      id="fraction-trx-modal"
      isOpen={isOpen}
      onClose={onClose}
      title={t("fraction.modal_title")}
      footer={footer}
      maxWidth="max-w-2xl"
    >
      <form id="fraction-trx-form" onSubmit={handleSubmit} className="flex flex-col gap-4">
        <p id="fraction-trx-asset" className="text-sm text-m3-on-surface-variant">
          {t("transaction.form_asset_label")}:{" "}
          <span className="font-medium text-m3-on-surface">{target.assetName}</span>
        </p>

        <FractionFigures
          idPrefix="fraction-trx"
          assetLabel={target.assetName}
          accountCurrency={accountCurrency}
          quantity={formData.quantity}
          cash={formData.cash}
          paidOn={formData.paidOn}
          onQuantityChange={(v) => handleChange("quantity", v)}
          onCashChange={(v) => handleChange("cash", v)}
          onPaidOnChange={(v) => handleChange("paidOn", v)}
        />

        {/* FRA-013A — the operation it belongs to: none by default */}
        <div className="flex flex-col gap-1">
          <SelectField
            id="fraction-trx-operation"
            label={t("fraction.operation_label")}
            value={formData.operationId}
            onChange={(e) => handleChange("operationId", e.target.value)}
            options={operationOptions}
            aria-describedby="fraction-trx-operation-help"
          />
          <p id="fraction-trx-operation-help" className="text-xs text-m3-on-surface-variant">
            {t("fraction.operation_help")}
          </p>
        </div>

        {/* FRA-025A — the core's summary of the Fraction as typed */}
        {summary && (
          <div
            id="fraction-trx-summary"
            role="status"
            className="rounded-2xl bg-m3-surface-container-high px-4 py-3 text-sm text-m3-on-surface"
          >
            <p>
              <Quantity {...summary.sold} />
            </p>
            <p className="text-m3-on-surface-variant">{summary.held}</p>
          </div>
        )}

        <TextareaField
          id="fraction-trx-note"
          label={t("transaction.form_note_label")}
          rows={2}
          value={formData.note}
          onChange={(e) => handleChange("note", e.target.value)}
          placeholder={t("transaction.form_note_placeholder")}
        />

        {error && (
          <p id="fraction-trx-error" role="alert" className="text-sm text-m3-error">
            {t(error.key, error.vars)}
          </p>
        )}
      </form>
    </FormModal>
  );
}
