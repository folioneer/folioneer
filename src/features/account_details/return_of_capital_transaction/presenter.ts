import type { ReturnOfCapitalError, Transaction } from "@/bindings";
import { microToFieldDecimal } from "@/lib/microUnits";
import { archivedAccountToI18n } from "@/ui/format/archivedAccount";
import type { I18nMessage } from "@/ui/format/i18n";
import { insufficientCashMessage } from "../shared/incomeErrors";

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
  /** ROC-010 — the total received is in the account's currency, though the asset's differs. */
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
      return { key: `error.${err.code}` };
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
 * typing changes none. Within one currency the rate is one, whatever was stored.
 */
export function toEditedReturnOfCapital(
  transaction: Transaction,
  assetCurrency: string,
  accountCurrency: string,
): EditedReturnOfCapital {
  const sameCurrency = assetCurrency === accountCurrency;
  return {
    transactionId: transaction.id,
    accountId: transaction.account_id,
    assetId: transaction.asset_id,
    date: transaction.date,
    amount:
      transaction.received_amount === null
        ? transaction.quantity
        : microToFieldDecimal(transaction.received_amount),
    exchangeRate: sameCurrency ? "1" : microToFieldDecimal(transaction.exchange_rate),
    note: transaction.note ?? "",
    amountInAccountCurrency: !sameCurrency && transaction.received_currency === accountCurrency,
  };
}
