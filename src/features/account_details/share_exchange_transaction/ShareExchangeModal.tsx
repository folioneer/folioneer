import { useCallback, useEffect, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useAssetCreationRequest } from "@/lib/assetCreationRequest";
import { logger } from "@/lib/logger";
import { formatQuantity, microToFormattedPrice } from "@/lib/microUnits";
import { Button } from "@/ui/components/button/Button";
import { CalcField } from "@/ui/components/field/CalcField";
import { CheckboxField } from "@/ui/components/field/CheckboxField";
import { ComboboxField } from "@/ui/components/field/ComboboxField";
import { DateField } from "@/ui/components/field/DateField";
import { TextareaField } from "@/ui/components/field/TextareaField";
import { FormModal } from "@/ui/components/modal/FormModal";
import { sortedByName } from "@/ui/format/choiceOptions";
import { FractionFields } from "../shared/fraction/FractionFields";
import {
  fractionSoldMessage,
  shareExchangeSummary,
  shareExchangeValueHint,
} from "../shared/presenter";
import { useReceivableAssets } from "./useReceivableAssets";
import {
  type ReceivableAsset,
  type ShareExchangeEditMode,
  type ShareExchangeTarget,
  useShareExchange,
} from "./useShareExchange";

interface ShareExchangeModalProps {
  isOpen: boolean;
  onClose: () => void;
  accountId: string;
  /** The holding given up. */
  target: ShareExchangeTarget;
  /** The asset a correction keeps (SHX-030); absent, the core's list is read (SHX-010). */
  receivable?: ReceivableAsset[];
  onSubmitSuccess: () => void;
  /** Present when correcting an exchange from a journal (SHX-030). */
  editMode?: ShareExchangeEditMode;
}

/**
 * window.md § share-exchange-form (#521's mocks) — a merger or an acquisition, or a spin-off
 * keeping the original and moving the percentage of its cost (#524), recorded from the holding: the asset and the quantities received, the value of a share received
 * (the price of the date by default, SHX-011A), an optional cash part, and the core's summary
 * of what moves (SHX-052). The same form corrects an exchange, its assets locked (SHX-030).
 */
export function ShareExchangeModal({
  isOpen,
  onClose,
  accountId,
  target,
  receivable,
  onSubmitSuccess,
  editMode,
}: ShareExchangeModalProps) {
  const { t, i18n } = useTranslation();
  const read = useReceivableAssets(receivable === undefined);
  const choices = receivable ?? read;

  useEffect(() => {
    logger.info("[ShareExchangeModal] mounted");
  }, []);

  const {
    formData,
    fraction,
    handleFractionChange,
    withFraction,
    assetReceived,
    valueBetweenCurrencies,
    cashBetweenCurrencies,
    heldQuantity,
    overHolding,
    percentageUnreadable,
    preview,
    refusal,
    isSubmitting,
    isFormValid,
    handleChange,
    handleSubmit,
  } = useShareExchange({ accountId, target, receivable: choices, onSubmitSuccess, editMode });

  // F31 — an asset received not created yet: the usual asset form, hosted by the shell, hands
  // back the id of the asset created, which the form then takes.
  const requestAsset = useAssetCreationRequest((state) => state.open);
  const createAsset = useCallback(
    (query: string) =>
      requestAsset({
        prefill: {
          name: query,
          reference: null,
          isin: null,
          currency: null,
          asset_class: null,
          exchange: null,
        },
        onCreated: (assetId) => handleChange("assetReceivedId", assetId),
      }),
    [requestAsset, handleChange],
  );

  const items = useMemo(
    () =>
      sortedByName(choices, (a) => a.name, i18n.language).map((a) => ({
        id: a.id,
        label: t("share_exchange.asset_option", {
          name: a.name,
          reference: a.reference,
          currency: a.currency,
        }),
      })),
    [choices, t, i18n.language],
  );

  const held = formatQuantity(heldQuantity);
  const givenError = overHolding
    ? t("transfer.error_over_holding", { held, reference: target.assetReference })
    : // FRA-024 — with a fraction, a quantity refused may be the fraction's: told below.
      refusal?.onQuantity && !withFraction
      ? t(refusal.message.key, refusal.message.vars)
      : undefined;
  const receivedReference = assetReceived?.reference ?? "";
  const valueHint =
    formData.value.trim() === "" && !editMode
      ? shareExchangeValueHint(
          preview,
          receivedReference,
          formData.date,
          assetReceived?.currency ?? "",
          i18n.language,
        )
      : null;
  const summary =
    preview && refusal === null
      ? [
          ...shareExchangeSummary(
            preview,
            target.assetReference,
            receivedReference,
            target.accountCurrency,
          ),
          // FRA-025 — the Fraction recorded with it.
          ...(preview.fraction
            ? [
                fractionSoldMessage(
                  preview.fraction,
                  receivedReference,
                  target.accountCurrency,
                  i18n.language,
                ),
              ]
            : []),
        ]
      : [];

  const footer = (
    <div className="flex items-center justify-end gap-2">
      <Button
        id="share-exchange-cancel"
        variant="secondary"
        onClick={onClose}
        disabled={isSubmitting}
      >
        {t("action.cancel")}
      </Button>
      <Button
        type="submit"
        form="share-exchange-form"
        id="share-exchange-submit"
        variant="primary"
        loading={isSubmitting}
        disabled={isSubmitting || !isFormValid}
      >
        {t(
          editMode
            ? "share_exchange.action_correct"
            : formData.spinOff
              ? "share_exchange.action_record_spin_off"
              : "share_exchange.action_record",
        )}
      </Button>
    </div>
  );

  return (
    <FormModal
      id="share-exchange-modal"
      isOpen={isOpen}
      onClose={onClose}
      title={t(editMode ? "share_exchange.edit_title" : "share_exchange.modal_title")}
      footer={footer}
      maxWidth="max-w-2xl"
    >
      <form id="share-exchange-form" onSubmit={handleSubmit} className="flex flex-col gap-4">
        <p id="share-exchange-holding" className="text-sm text-m3-on-surface">
          {t("write_off.asset_label")} <span className="font-semibold">{target.assetName}</span>
          {" · "}
          {t("transfer.holding_line", {
            quantity: held,
            reference: target.assetReference,
            price: microToFormattedPrice(target.averagePriceMicro),
            account: target.accountName,
          })}
        </p>

        {/* #524 — what the company did: an exchange, or a spin-off keeping the original. */}
        <fieldset className="flex flex-col gap-2">
          <legend className="m3-input-label">{t("share_exchange.kind_label")}</legend>
          {(["exchange", "spin-off"] as const).map((kind) => (
            <label
              key={kind}
              className="flex items-center gap-3 text-sm text-m3-on-surface cursor-pointer"
            >
              <input
                type="radio"
                id={`share-exchange-kind-${kind}`}
                name="share-exchange-kind"
                className="accent-m3-primary w-4 h-4"
                checked={formData.spinOff === (kind === "spin-off")}
                onChange={() => handleChange("spinOff", kind === "spin-off")}
                disabled={!!editMode}
              />
              {t(
                kind === "spin-off"
                  ? "share_exchange.kind_spin_off"
                  : "share_exchange.kind_exchange",
              )}
            </label>
          ))}
        </fieldset>

        <DateField
          id="share-exchange-date"
          label={t("transaction.form_date_label")}
          value={formData.date}
          onChange={(e) => handleChange("date", e.target.value)}
          required
        />

        <div className="flex flex-col gap-1">
          <ComboboxField
            id="share-exchange-asset-received"
            label={t("share_exchange.form_asset_received_label")}
            items={items}
            displayKey="label"
            idKey="id"
            value={formData.assetReceivedId}
            onChange={(id) => handleChange("assetReceivedId", id)}
            disabled={!!editMode}
            onCreateNew={editMode ? undefined : createAsset}
            createLabel={editMode ? undefined : t("asset.create_new")}
          />
          {!editMode && (
            <p className="text-xs text-m3-on-surface-variant">
              {t("share_exchange.asset_received_hint")}
            </p>
          )}
        </div>

        <div className="grid grid-cols-2 gap-4">
          {formData.spinOff ? (
            <CalcField
              id="share-exchange-percentage"
              label={t("share_exchange.form_percentage_label")}
              value={formData.percentage}
              onValueChange={(v) => handleChange("percentage", v)}
              error={
                percentageUnreadable
                  ? t("share_exchange.error_SpinOffPercentageOutOfRange")
                  : undefined
              }
            />
          ) : (
            <CalcField
              id="share-exchange-given"
              label={t("share_exchange.form_given_label")}
              value={formData.given}
              onValueChange={(v) => handleChange("given", v)}
              error={givenError}
              required
            />
          )}
          <CalcField
            id="share-exchange-received"
            label={t(
              withFraction
                ? "share_exchange.form_received_delivered_label"
                : "share_exchange.form_received_label",
            )}
            value={formData.received}
            onValueChange={(v) => handleChange("received", v)}
            required
          />
        </div>

        {formData.spinOff && (
          <p
            id="share-exchange-percentage-hint"
            className="text-xs text-m3-on-surface-variant -mt-2"
          >
            {t("share_exchange.percentage_hint")}
          </p>
        )}

        <div className="flex flex-col gap-1">
          <CalcField
            id="share-exchange-value"
            label={t("share_exchange.form_value_label", {
              currency: assetReceived?.currency ?? "",
            })}
            value={formData.value}
            onValueChange={(v) => handleChange("value", v)}
          />
          {valueHint && (
            <p id="share-exchange-value-hint" className="text-xs text-m3-on-surface-variant">
              {t(valueHint.key, valueHint.vars)}
            </p>
          )}
        </div>
        {valueBetweenCurrencies && assetReceived && (
          <CalcField
            id="share-exchange-value-rate"
            label={t("share_exchange.form_rate_label", {
              from: assetReceived.currency,
              to: target.accountCurrency,
            })}
            value={formData.valueRate}
            onValueChange={(v) => handleChange("valueRate", v)}
          />
        )}

        {!formData.spinOff && (
          <CheckboxField
            id="share-exchange-has-cash"
            label={t("share_exchange.form_has_cash_label")}
            checked={formData.hasCash}
            onChange={(checked) => handleChange("hasCash", checked)}
          />
        )}
        {formData.hasCash && !formData.spinOff && (
          <div className="grid grid-cols-2 gap-4">
            <CalcField
              id="share-exchange-cash"
              label={t("share_exchange.form_cash_label", { currency: target.assetCurrency })}
              value={formData.cash}
              onValueChange={(v) => handleChange("cash", v)}
              required
            />
            {cashBetweenCurrencies && (
              <CalcField
                id="share-exchange-cash-rate"
                label={t("share_exchange.form_rate_label", {
                  from: target.assetCurrency,
                  to: target.accountCurrency,
                })}
                value={formData.cashRate}
                onValueChange={(v) => handleChange("cashRate", v)}
                required
              />
            )}
          </div>
        )}

        {/* FRA-024 — a fraction of the shares received sold for cash; not on a correction */}
        {!editMode && assetReceived && (
          <FractionFields
            idPrefix="share-exchange"
            assetLabel={receivedReference}
            accountCurrency={target.accountCurrency}
            data={fraction}
            onChange={handleFractionChange}
          />
        )}

        {summary.length > 0 && (
          <div
            id="share-exchange-summary"
            className="flex flex-col gap-1 rounded-xl bg-m3-surface-container-high px-4 py-3 text-sm"
          >
            {summary.map((line, i) => (
              <p
                key={line.key}
                className={i === 0 ? "text-m3-on-surface" : "text-m3-on-surface-variant"}
              >
                {t(line.key, line.vars)}
              </p>
            ))}
          </div>
        )}

        <TextareaField
          id="share-exchange-note"
          label={t("transaction.form_note_label")}
          rows={2}
          value={formData.note}
          onChange={(e) => handleChange("note", e.target.value)}
          placeholder={t("transaction.form_note_placeholder")}
        />

        {/* A refusal for lack of units has no quantity given to sit under on a spin-off. */}
        {refusal && (!refusal.onQuantity || formData.spinOff || withFraction) && (
          <p id="share-exchange-error" role="alert" className="text-sm text-m3-error">
            {t(refusal.message.key, refusal.message.vars)}
          </p>
        )}
      </form>
    </FormModal>
  );
}
