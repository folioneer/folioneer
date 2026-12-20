import type { AccountError } from "@/bindings";
import { archivedAccountToI18n } from "@/ui/format/archivedAccount";
import type { I18nMessage } from "@/ui/format/i18n";
import { insufficientCashMessage } from "../shared/incomeErrors";

/**
 * F27 — maps a refused Account Fee, recorded or corrected, to its message: a withdrawal's
 * (AFE-010, AFE-030). The codes the form never meets fall back to the generic message.
 */
export function accountFeeErrorToI18n(err: AccountError): I18nMessage {
  switch (err.code) {
    case "InsufficientCash":
      return insufficientCashMessage(err);
    case "ArchivedAccount":
      return archivedAccountToI18n(err);
    case "AccountNotFound":
    case "TransactionNotFound":
    case "AmountNotPositive":
    case "AmountOutOfRange":
    case "QuantityOutOfRange":
    case "InvalidDate":
    case "DateInFuture":
    case "DateTooOld":
    case "DatabaseError":
      return { key: `error.${err.code}` };
    default:
      return { key: "error.Unknown" };
  }
}
