import type { AccountError, OpenHoldingError, TransactionDraftError } from "@/bindings";
import { formatAmount, formatExactQuantity } from "@/lib/shownFigures";
import { archivedAccountToI18n } from "@/ui/format/archivedAccount";
import { formatIsoDateNumeric } from "@/ui/format/date";
import type { I18nMessage } from "@/ui/format/i18n";

/**
 * F27 — Maps any transaction-BC mutation error (buy / sell / correct / cancel /
 * deposit / withdrawal / open holding) to an i18n key + interpolation vars.
 * Pure function: no React, no useTranslation. Micros formatting is performed
 * here (via the project's `formatAmount` data helper) so components do not
 * need to know about the underlying numeric scale.
 *
 * Handles the codes reachable for these commands; `AccountError` is a BC-wide
 * union, so any unreachable variant falls through to `error.Unknown`.
 */
export function transactionMutationErrorToI18n(err: AccountError | OpenHoldingError): I18nMessage {
  switch (err.code) {
    case "InsufficientCash":
      return {
        key: "cash.insufficient_cash_inline",
        vars: {
          balance: formatAmount(err.current_balance_micros),
          currency: err.currency,
        },
      };
    case "ArchivedAccount":
      return archivedAccountToI18n(err);
    case "Oversell":
      return {
        key: "error.Oversell",
        vars: {
          available: formatExactQuantity(err.available),
          requested: formatExactQuantity(err.requested),
        },
      };
    case "ExchangeRateMissing":
      return {
        key: "error.ExchangeRateMissing",
        vars: { from: err.from_currency, to: err.to_currency },
      };
    // DIV-029 — the currency of an amount paid is missing, or neither of the two.
    case "PaymentCurrencyMissing":
    case "PaymentCurrencyNeither":
      return {
        key: `error.${err.code}`,
        vars: { asset: err.asset_currency, account: err.account_currency },
      };
    case "ClosedPosition":
    case "CascadingOversell":
    // DIV-045 — a change that would leave a dividend before its asset was first held.
    case "DividendBeforeHolding":
    // FSD-040 — free shares moved to where their asset was not held.
    case "FreeSharesNotHeld":
    // ROC-031 — or a return of capital.
    case "ReturnOfCapitalBeforeHolding":
    case "TransactionNotFound":
    case "AccountNotFound":
    case "NameAlreadyExists":
    case "DatabaseError":
    case "InvalidDate":
    case "DateInFuture":
    case "DateTooOld":
    case "QuantityNotPositive":
    case "AmountNotPositive":
    case "UnitPriceNegative":
    case "UnitPriceOutOfRange":
    case "QuantityOutOfRange":
    case "AmountOutOfRange":
    case "FeesNegative":
    case "ExchangeRateNotPositive":
    case "ExchangeRateNotOne":
    case "PaymentTakesNoRate":
    case "TotalAmountNotPositive":
    case "TotalAmountBelowFees":
    case "AssetNotFound":
    case "ArchivedAsset":
    case "OpeningBalanceOnCashAsset":
    case "TradeOnCashAsset":
    case "ArchivedAssetSell":
    case "InvalidTotalCost":
    // FRA-030 / FRA-041 — a Fraction corrected out of its bounds; a group already gone.
    case "FractionNotBelowOneShare":
    case "FractionWithFeesOrRate":
    case "OperationGroupNotFound":
      return { key: `error.${err.code}` };
    // SHX-031 / SHX-040 — a part of a share exchange is corrected and removed as the exchange.
    case "PartOfShareExchange":
    case "ShareExchangeNotFound":
      return { key: `share_exchange.error_${err.code}` };
    default:
      return { key: "error.Unknown" };
  }
}

/**
 * CSH-081 — a purchase refused; one the cash does not cover says what to record first. The
 * figure is the cash where the replay fails: on the purchase's date, or at a later debit the
 * purchase would leave short (CSH-080), never today's.
 */
export function purchaseErrorToI18n(err: AccountError): I18nMessage {
  const message = transactionMutationErrorToI18n(err);
  return err.code === "InsufficientCash"
    ? { ...message, key: "transaction.purchase_insufficient_cash" }
    : message;
}

/**
 * F27 — Maps the first problem of a transaction draft (TRX-062) to an i18n key: a field
 * not filled yet, or the recording rejection the draft would meet.
 */
export function transactionDraftErrorToI18n(err: TransactionDraftError): I18nMessage {
  switch (err.code) {
    case "AccountMissing":
      return { key: "transaction.error_validation_account" };
    case "AssetMissing":
      return { key: "transaction.error_validation_asset" };
    case "DateMissing":
      return { key: "transaction.error_validation_date" };
    case "TotalCostMissing":
      return { key: "transaction.error_validation_total_cost" };
    default:
      return transactionMutationErrorToI18n(err);
  }
}

/**
 * F27 — Maps a transaction-load failure (`getTransactions` /
 * `getAccountJournal`) to an i18n key. Pure function: no React, no
 * useTranslation. `AccountError` is a BC-wide union; only the read-path codes
 * are mapped and any unreachable variant falls through to `error.Unknown`.
 */
export function transactionLoadErrorToI18n(err: AccountError): I18nMessage {
  switch (err.code) {
    case "DatabaseError":
    case "AccountNotFound":
      return { key: `error.${err.code}` };
    default:
      return { key: "error.Unknown" };
  }
}

/**
 * SEL-046 / WOF-055 — the refusal of a sale or a write-off for lack of units, recorded or
 * corrected, as it shows under the quantity: what was held of `reference` on `isoDate`, or
 * that a later transaction would be left short; null for any other refusal. Each feature that takes
 * units out has its own copy (DEBT-008); a change here is made there too.
 */
export function takeOutRefusal(
  error: { code: string; available?: string },
  reference: string,
  isoDate: string,
  locale: string,
): I18nMessage | null {
  const date = formatIsoDateNumeric(isoDate, locale);
  switch (error.code) {
    case "Oversell":
      if (error.available === undefined) return null;
      return {
        key: "transaction.error_over_held_on",
        vars: { held: formatExactQuantity(error.available), reference, date },
      };
    case "ClosedPosition":
      return { key: "transaction.error_none_held_on", vars: { reference, date } };
    case "CascadingOversell":
      return { key: "transaction.error_later_left_short" };
    default:
      return null;
  }
}
