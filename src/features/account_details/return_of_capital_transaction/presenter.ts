import type { ReturnOfCapitalError, Transaction } from "@/bindings";
import { microToFieldDecimal } from "@/lib/microUnits";
import { archivedAccountToI18n } from "@/ui/format/archivedAccount";
import type { I18nMessage } from "@/ui/format/i18n";
import { insufficientCashMessage, paymentCurrencyMessage } from "../shared/incomeErrors";

/** The recorded return of capital being corrected (ROC-030): its account and asset are fixed. */
export interface EditedReturnOfCapital {
  transactionId: string;
  accountId: string;
  assetId: string;
  date: string;
  /** Decimal strings, as the fields show them. */
  amount: string;
  exchangeRate: string;
  note: string;
  /** ROC-010 — the total received is in the account's currency: it has no rate. */
  amountInAccountCurrency: boolean;
}

/**
 * F27 — what recording or correcting a return of capital was refused for, as the form says
 * it. The codes the two commands can answer are listed; any other is the generic sentence.
 */
export function returnOfCapitalErrorToI18n(err: ReturnOfCapitalError): I18nMessage {
  switch (err.code) {
    case "AccountNotFound":
    case "DatabaseError":
    case "AssetNotFound":
    case "TransactionNotFound":
    case "AmountNotPositive":
    case "AmountOutOfRange":
    case "ExchangeRateNotPositive":
    case "ExchangeRateNotOne":
    case "DateInFuture":
    case "DateTooOld":
    case "InvalidDate":
    // ROC-020 — a total received that converts to nothing in the account's currency.
    case "TotalAmountNotPositive":
    case "PaymentTakesNoRate":
      return { key: `error.${err.code}` };
    // ROC-010 — the currency of the total is missing, or neither of the two.
    case "PaymentCurrencyMissing":
    case "PaymentCurrencyNeither":
      return paymentCurrencyMessage(err);
    case "ExchangeRateMissing":
      return {
        key: "error.ExchangeRateMissing",
        vars: { from: err.from_currency, to: err.to_currency },
      };
    // ROC-011 — the asset was never held on its date or before it.
    case "ReturnOfCapitalBeforeHolding":
      return { key: "return_of_capital.error_not_held_on_date" };
    // ROC-S9 — a correction or a later debit left short of cash.
    case "InsufficientCash":
      return insufficientCashMessage(err);
    case "ArchivedAccount":
      return archivedAccountToI18n(err);
    default:
      return { key: "error.Unknown" };
  }
}

/**
 * What the correction's form opens with (ROC-030): the figures exact, so that saving without
 * typing changes none. A total in the account's currency has no rate to show, and the
 * recorded rate is not that of a currency the asset took since.
 */
export function toEditedReturnOfCapital(
  transaction: Transaction,
  assetCurrency: string,
  accountCurrency: string,
): EditedReturnOfCapital {
  const inAccountCurrency =
    assetCurrency === accountCurrency || transaction.received_currency === accountCurrency;
  return {
    transactionId: transaction.id,
    accountId: transaction.account_id,
    assetId: transaction.asset_id,
    date: transaction.date,
    amount:
      transaction.received_amount === null
        ? transaction.quantity
        : microToFieldDecimal(transaction.received_amount),
    exchangeRate:
      !inAccountCurrency && transaction.received_currency === assetCurrency
        ? microToFieldDecimal(transaction.exchange_rate)
        : "",
    note: transaction.note ?? "",
    amountInAccountCurrency: inAccountCurrency,
  };
}
