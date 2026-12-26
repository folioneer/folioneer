import { useState } from "react";

/** The currency an amount paid is in, and what a form shows for it. */
interface PaymentCurrency {
  /** The two currencies differ: which one the amount is in is asked. */
  showCurrencyChoice: boolean;
  /** The amount is in the asset's currency, and that is not the account's: its rate is asked. */
  showExchangeRate: boolean;
  /** The currency the amount is in, as it is sent. */
  amountCurrency: string;
  amountInAccountCurrency: boolean;
  setAmountInAccountCurrency: (inAccountCurrency: boolean) => void;
}

/**
 * DIV-029 / ROC-010 — a dividend or a return of capital is in the asset's currency with its
 * rate, or in the account's with none. `assetCurrency` is null until an asset is chosen.
 */
export function usePaymentCurrency(
  assetCurrency: string | null,
  accountCurrency: string,
  recordedInAccountCurrency = false,
): PaymentCurrency {
  const [chosen, setAmountInAccountCurrency] = useState(recordedInAccountCurrency);
  const showCurrencyChoice = assetCurrency !== null && assetCurrency !== accountCurrency;
  const amountInAccountCurrency = !showCurrencyChoice || chosen;
  return {
    showCurrencyChoice,
    showExchangeRate: !amountInAccountCurrency,
    amountCurrency:
      amountInAccountCurrency || assetCurrency === null ? accountCurrency : assetCurrency,
    amountInAccountCurrency,
    setAmountInAccountCurrency,
  };
}
