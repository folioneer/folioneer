import { useTranslation } from "react-i18next";
import { CalcField } from "@/ui/components/field/CalcField";
import { CheckboxField } from "@/ui/components/field/CheckboxField";
import { DateField } from "@/ui/components/field/DateField";
import type { FractionFormData } from "./useFractionPart";

interface FractionFieldsProps {
  /** F25 — prefix of the fields' stable ids. */
  idPrefix: string;
  /** The asset whose fraction is sold, as its label names it. */
  assetLabel: string;
  /** The account's currency: the cash's. */
  accountCurrency: string;
  data: FractionFormData;
  onChange: <K extends keyof FractionFormData>(field: K, value: FractionFormData[K]) => void;
  /** The core's summary of the Fraction, once previewed (FRA-025). */
  summary?: string[];
}

/** FRA-024 — "A fraction was sold for cash": the fraction, its cash and the day it was paid. */
export function FractionFields({
  idPrefix,
  assetLabel,
  accountCurrency,
  data,
  onChange,
  summary,
}: FractionFieldsProps) {
  const { t, i18n } = useTranslation();
  return (
    <div className="flex flex-col gap-3">
      <CheckboxField
        id={`${idPrefix}-fraction-sold`}
        label={t("fraction.sold_label")}
        checked={data.sold}
        onChange={(checked) => onChange("sold", checked)}
      />
      {data.sold && (
        <>
          <div className="grid grid-cols-3 gap-4">
            <CalcField
              id={`${idPrefix}-fraction-quantity`}
              label={t("fraction.quantity_label", { asset: assetLabel })}
              value={data.quantity}
              onValueChange={(v) => onChange("quantity", v)}
              placeholder={t("fraction.figure_placeholder")}
              required
            />
            <CalcField
              id={`${idPrefix}-fraction-cash`}
              label={t("fraction.cash_label", { currency: accountCurrency })}
              value={data.cash}
              onValueChange={(v) => onChange("cash", v)}
              placeholder={t("fraction.figure_placeholder")}
              required
            />
            <DateField
              id={`${idPrefix}-fraction-paid-on`}
              label={t("fraction.paid_on_label")}
              value={data.paidOn}
              onChange={(e) => onChange("paidOn", e.target.value)}
              locale={i18n.language}
              aria-describedby={`${idPrefix}-fraction-paid-on-help`}
              required
            />
          </div>
          <p
            id={`${idPrefix}-fraction-paid-on-help`}
            className="-mt-1 text-xs text-m3-on-surface-variant"
          >
            {t("fraction.paid_on_help")}
          </p>
        </>
      )}
      {data.sold && summary && summary.length > 0 && (
        <div
          id={`${idPrefix}-fraction-summary`}
          role="status"
          className="rounded-2xl bg-m3-surface-container-high px-4 py-3 text-sm text-m3-on-surface"
        >
          {summary.map((line, index) => (
            <p key={line} className={index > 0 ? "text-m3-on-surface-variant" : undefined}>
              {line}
            </p>
          ))}
        </div>
      )}
    </div>
  );
}
