import type { AccountError, DividendError, InterestError, TransactionDraftError } from "@/bindings";
import { microToFormatted } from "@/lib/microUnits";
import { archivedAccountToI18n } from "@/ui/format/archivedAccount";
import type { I18nMessage } from "@/ui/format/i18n";

/** CSH-081 — the cash on the operation's date or after, when a write would leave a debit short of it. */
export function insufficientCashMessage(
  err: Extract<AccountError, { code: "InsufficientCash" }>,
): I18nMessage {
  return {
    key: "cash.insufficient_cash_inline",
    vars: { balance: microToFormatted(err.current_balance_micros, 2), currency: err.currency },
  };
}

/** DIV-029 — the two currencies an amount paid can be in, when it was said in none of them. */
export function paymentCurrencyMessage(
  err: Extract<AccountError, { code: "PaymentCurrencyMissing" | "PaymentCurrencyNeither" }>,
): I18nMessage {
  return {
    key: `error.${err.code}`,
    vars: { asset: err.asset_currency, account: err.account_currency },
  };
}

/**
 * F27 — Maps the `record_dividend` error surface to an i18n key. `DividendError`
 * is an untagged union of two tagged leaves (`AccountError` |
 * `DividendTask`) whose combined `code` set is wider than what the
 * command can actually raise, so this switch lists the reachable codes
 * and falls back to a generic key for any other — mirroring
 * `priceRefreshBlockedErrorToI18n` rather than the `never`-exhaustive style used
 * for narrow single-type errors.
 */
export function dividendErrorToI18n(err: DividendError): I18nMessage {
  switch (err.code) {
    case "AccountNotFound":
    case "DatabaseError":
    case "AssetNotFound":
    case "DividendOnCashAsset":
    case "AmountNotPositive":
    case "ExchangeRateNotPositive":
    case "DateInFuture":
    case "DateTooOld":
    case "InvalidDate":
    // DIV-040 — a correction that dates the dividend before its asset was first held.
    case "DividendBeforeHolding":
    // DIV-022 / DIV-022A — an amount that converts to nothing in the account's currency, and
    // a rate other than one between the same currency.
    case "TotalAmountNotPositive":
    case "ExchangeRateNotOne":
    case "PaymentTakesNoRate":
      return { key: `error.${err.code}` };
    // DIV-021 / TRX-020 — a dividend's quantity is its amount: past a trillion, either code
    // says the figure is too large.
    case "QuantityOutOfRange":
    case "AmountOutOfRange":
      return { key: "error.AmountOutOfRange" };
    case "PaymentCurrencyMissing":
    case "PaymentCurrencyNeither":
      return paymentCurrencyMessage(err);
    case "ExchangeRateMissing":
      return {
        key: "error.ExchangeRateMissing",
        vars: { from: err.from_currency, to: err.to_currency },
      };
    case "InsufficientCash":
      return insufficientCashMessage(err);
    case "ArchivedAccount":
      return archivedAccountToI18n(err);
    // DIV-011 — a dividend is judged on its date, not today.
    case "AssetNotHeld":
      return { key: "dividend.error_not_held_on_date" };
    default:
      return { key: "error.Unknown" };
  }
}

/**
 * DIV-021 — the message of a dividend draft's problem: a dividend's quantity is its amount,
 * so a quantity past the limit is said as the amount past a trillion.
 */
export function dividendDraftMessage(
  problem: TransactionDraftError | null,
  message: I18nMessage | null,
): I18nMessage | null {
  return problem?.code === "QuantityOutOfRange" ? { key: "error.AmountOutOfRange" } : message;
}

/**
 * F27 — Maps the interest error surfaces to an i18n key (INT-021/011/040).
 * Covers both the create path (`InterestError`) and the edit path
 * (`AccountError`, via `correct_transaction`). Every reachable code resolves to
 * `error.{code}`; `InsufficientCash` says the cash on that date or after. The two
 * holding-internal codes that never reach the wire
 * (`NegativeQuantity`, `NegativeAveragePrice`) have no i18n key, so they fall
 * back to `error.Unknown`.
 */
export function interestErrorToI18n(err: InterestError | AccountError): I18nMessage {
  if (err.code === "NegativeQuantity" || err.code === "NegativeAveragePrice") {
    return { key: "error.Unknown" };
  }
  if (err.code === "InsufficientCash") {
    return insufficientCashMessage(err);
  }
  if (err.code === "ArchivedAccount") return archivedAccountToI18n(err);
  return { key: `error.${err.code}` };
}
