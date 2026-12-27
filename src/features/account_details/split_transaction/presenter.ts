import type { AccountError, SplitError, TransactionDraftError } from "@/bindings";
import { archivedAccountToI18n } from "@/ui/format/archivedAccount";
import type { I18nMessage } from "@/ui/format/i18n";
import { transactionDraftErrorToI18n } from "../shared/recordingErrors";

/** SPL-012 — nothing was held on the split's date: the split's own sentence, not a sale's. */
const NOTHING_HELD: I18nMessage = { key: "split.error_nothing_held" };

/** MKT-237 — why a split could not be marked as handled, or its mark removed. */
export function splitMarkErrorToI18n(err: AccountError): I18nMessage {
  switch (err.code) {
    case "ArchivedAccount":
      return archivedAccountToI18n(err);
    case "SplitNotUnrecorded":
    case "SplitNotMarked":
    case "AccountNotFound":
    case "InvalidDate":
    case "DatabaseError":
      return { key: `error.${err.code}` };
    default:
      return { key: "error.Unknown" };
  }
}

/** SPL-011 / SPL-061 — a problem with the ratio, stated under it; null for any other. */
export function splitRatioProblemToI18n(code: string | null): I18nMessage | null {
  switch (code) {
    case "SplitFactorNotPositive":
    case "SplitFactorIsOne":
      return { key: "transaction.error_validation_split_ratio" };
    // SPL-011 — a factor past a trillion.
    case "AmountOutOfRange":
      return { key: "split.error_factor_too_large" };
    // TRX-024C — a quantity held the rescale would push past what can be stored.
    case "QuantityOutOfRange":
      return { key: "split.error_quantity_too_large" };
    // SPL-062 / TRX-020 — an average price the rescale would push past a trillion.
    case "UnitPriceOutOfRange":
      return { key: "split.error_average_price_too_large" };
    default:
      return null;
  }
}

/**
 * F27 — a split refused on save, recorded (`SplitError`) or corrected (`AccountError`,
 * SPL-011/012/021/030), in the split's own words; the two holding-internal codes that
 * never reach the wire (`NegativeQuantity`, `NegativeAveragePrice`) fall back to
 * `error.Unknown`.
 */
export function splitErrorToI18n(err: SplitError | AccountError): I18nMessage {
  return splitRatioProblemToI18n(err.code) ?? splitFractionErrorToI18n(err);
}

/** SPL-061 / SPL-064 — a problem of the draft that is not the ratio's, stated in the modal's alert. */
export function splitDraftProblemToI18n(err: TransactionDraftError): I18nMessage {
  return err.code === "ClosedPosition" ? NOTHING_HELD : transactionDraftErrorToI18n(err);
}

/**
 * FRA-025 — the Fraction sold with a split refused on its preview, which runs once the split
 * itself checks out: a figure out of range is the Fraction's, never the ratio's.
 */
export function splitFractionErrorToI18n(err: SplitError | AccountError): I18nMessage {
  if (err.code === "ArchivedAccount") return archivedAccountToI18n(err);
  if (err.code === "ClosedPosition") return NOTHING_HELD;
  if (err.code === "NegativeQuantity" || err.code === "NegativeAveragePrice") {
    return { key: "error.Unknown" };
  }
  return { key: `error.${err.code}` };
}
