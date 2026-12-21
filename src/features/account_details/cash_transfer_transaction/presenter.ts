import type { TransferError } from "@/bindings";
import { archivedAccountToI18n } from "@/ui/format/archivedAccount";
import type { I18nMessage } from "@/ui/format/i18n";
import { insufficientCashMessage } from "../shared/incomeErrors";

/** TRF-071 — a refusal of the cash transfer form, and whether it shows under the amount. */
export interface CashTransferRefusal {
  message: I18nMessage;
  onAmount: boolean;
}

const inAlert = (message: I18nMessage): CashTransferRefusal => ({ message, onAmount: false });

/**
 * F27 / TRF-071 — a cash transfer refused, previewed, recorded or corrected, in the cash
 * transfer form's words: an amount past the cash line's limit (TRX-024C) is stated under the
 * amount; any other refusal in the form's alert. The two holding-internal codes that never
 * reach the wire fall back to `error.Unknown`.
 */
export function cashTransferErrorToI18n(err: TransferError): CashTransferRefusal {
  switch (err.code) {
    case "QuantityOutOfRange":
      return { message: { key: "cash_transfer.error_amount_too_large" }, onAmount: true };
    case "TransferToSameAccount":
      return inAlert({ key: "cash_transfer.error_same_account" });
    case "TransferNotFound":
      return inAlert({ key: "cash_transfer.error_not_found" });
    case "TransferRateNotOne":
      return inAlert({ key: "cash_transfer.error_rate_not_one" });
    case "TransferRateMissing":
      return inAlert({
        key: "cash_transfer.error_rate_missing",
        vars: { from: err.from_currency, to: err.to_currency },
      });
    // TRF-073 / CSH-080 — a cash transfer that would leave an account short of cash.
    case "InsufficientCash":
      return inAlert(insufficientCashMessage(err));
    case "ArchivedAccount":
      return inAlert(archivedAccountToI18n(err));
    case "NegativeQuantity":
    case "NegativeAveragePrice":
      return inAlert({ key: "error.Unknown" });
    default:
      return inAlert({ key: `error.${err.code}` });
  }
}
