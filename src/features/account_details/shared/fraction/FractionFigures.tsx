import { useTranslation } from "react-i18next";
import { CalcField } from "@/ui/components/field/CalcField";
import { DateField } from "@/ui/components/field/DateField";

interface FractionFiguresProps {
  /** F25 — prefix of the fields' stable ids. */
  idPrefix: string;
  /** The asset whose fraction is sold, as its label names it. */
  assetLabel: string;
  /** The account's currency: the cash's. */
  accountCurrency: string;
  quantity: string;
  cash: string;
  paidOn: string;
  onQuantityChange: (value: string) => void;
  onCashChange: (value: string) => void;
  onPaidOnChange: (value: string) => void;
  /** The id of the help text under the day it was paid, when the form shows one. */
  paidOnHelpId?: string;
}

/** FRA-010 — a Fraction's figures: the fraction, the cash paid for it, the day it was paid. */
export function FractionFigures({
  idPrefix,
  assetLabel,
  accountCurrency,
  quantity,
  cash,
  paidOn,
  onQuantityChange,
  onCashChange,
  onPaidOnChange,
  paidOnHelpId,
}: FractionFiguresProps) {
  const { t, i18n } = useTranslation();
  return (
    <div className="grid grid-cols-3 gap-4">
      <CalcField
        id={`${idPrefix}-fraction-quantity`}
        label={t("fraction.quantity_label", { asset: assetLabel })}
        value={quantity}
        onValueChange={onQuantityChange}
        placeholder={t("fraction.figure_placeholder")}
        required
      />
      <CalcField
        id={`${idPrefix}-fraction-cash`}
        label={t("fraction.cash_label", { currency: accountCurrency })}
        value={cash}
        onValueChange={onCashChange}
        placeholder={t("fraction.figure_placeholder")}
        required
      />
      <DateField
        id={`${idPrefix}-fraction-paid-on`}
        label={t("fraction.paid_on_label")}
        value={paidOn}
        onChange={(e) => onPaidOnChange(e.target.value)}
        locale={i18n.language}
        aria-describedby={paidOnHelpId}
        required
      />
    </div>
  );
}
