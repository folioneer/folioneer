import { Button } from "@/ui/components/button/Button";

interface PaymentCurrencyToggleProps {
  /** Stable-id prefix, e.g. "dividend-trx-currency" → "dividend-trx-currency-asset" / "-account". */
  id: string;
  /** What the choice is about, and its two values, in the form's own words. */
  label: string;
  assetLabel: string;
  accountLabel: string;
  inAccountCurrency: boolean;
  onChange: (inAccountCurrency: boolean) => void;
}

/**
 * DIV-029 / ROC-010 — which of the two currencies the amount paid is in: the asset's, or the
 * account's. Shown only when they differ.
 */
export function PaymentCurrencyToggle({
  id,
  label,
  assetLabel,
  accountLabel,
  inAccountCurrency,
  onChange,
}: PaymentCurrencyToggleProps) {
  return (
    <div className="flex flex-col gap-1.5">
      <span id={`${id}-label`} className="m3-input-label">
        {label}
      </span>
      <div
        role="radiogroup"
        aria-labelledby={`${id}-label`}
        className="flex w-fit gap-1 rounded-2xl bg-m3-surface-variant p-1"
      >
        <Button
          id={`${id}-asset`}
          size="sm"
          role="radio"
          aria-checked={!inAccountCurrency}
          variant={inAccountCurrency ? "ghost" : "primary"}
          onClick={() => onChange(false)}
        >
          {assetLabel}
        </Button>
        <Button
          id={`${id}-account`}
          size="sm"
          role="radio"
          aria-checked={inAccountCurrency}
          variant={inAccountCurrency ? "primary" : "ghost"}
          onClick={() => onChange(true)}
        >
          {accountLabel}
        </Button>
      </div>
    </div>
  );
}
