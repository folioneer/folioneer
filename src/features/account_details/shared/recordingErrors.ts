import type {
  AccountError,
  FreeSharesError,
  ManagementFeeError,
  SplitError,
  TransactionDraftError,
} from "@/bindings";
import { formatQuantity } from "@/lib/microUnits";
import { archivedAccountToI18n } from "@/ui/format/archivedAccount";
import type { I18nMessage } from "@/ui/format/i18n";

/**
 * F27 — Maps the free-shares error surfaces to an i18n key (FSD-021/011/040).
 * Covers both the create path (`FreeSharesError`) and the edit path
 * (`AccountError`, via `correct_transaction`). Every reachable code resolves to
 * `error.{code}`; the two holding-internal codes that never reach the wire
 * (`NegativeQuantity`, `NegativeAveragePrice`) have no i18n key, so they fall
 * back to `error.Unknown`.
 */
export function freeSharesErrorToI18n(err: FreeSharesError | AccountError): I18nMessage {
  if (err.code === "ArchivedAccount") return archivedAccountToI18n(err);
  if (err.code === "NegativeQuantity" || err.code === "NegativeAveragePrice") {
    return { key: "error.Unknown" };
  }
  return { key: `error.${err.code}` };
}

/**
 * F27 — Maps the first problem of a purchase or sale draft (TRX-062) to an i18n key: a
 * field not filled yet, an oversell with both quantities, or the recording rejection.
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
    case "Oversell":
      return {
        key: "error.Oversell",
        vars: {
          available: formatQuantity(err.available, 6),
          requested: formatQuantity(err.requested, 6),
        },
      };
    default:
      return { key: `error.${err.code}` };
  }
}

/**
 * F27 — Maps the split error surfaces to an i18n key (SPL-011/012/021/030).
 * Covers both the create path (`SplitError`) and the edit path
 * (`AccountError`, via `correct_transaction`). Every reachable code resolves to
 * `error.{code}`; the two holding-internal codes that never reach the wire
 * (`NegativeQuantity`, `NegativeAveragePrice`) have no i18n key, so they fall
 * back to `error.Unknown`.
 */
export function splitErrorToI18n(err: SplitError | AccountError): I18nMessage {
  if (err.code === "ArchivedAccount") return archivedAccountToI18n(err);
  if (err.code === "NegativeQuantity" || err.code === "NegativeAveragePrice") {
    return { key: "error.Unknown" };
  }
  return { key: `error.${err.code}` };
}

/**
 * F27 — Maps the management-fee error surfaces to an i18n key (FEE-021/011/027).
 * Covers the one-off record path (`ManagementFeeError`, which folds the cross-BC
 * `AssetNotFound` / `AssetNotHeld` / `ManagementFeeOnCashAsset` checks together
 * with account-BC rejections) and the schedule-CRUD path (`AccountError`). Every
 * reachable code resolves to `error.{code}`.
 */
export function managementFeeErrorToI18n(err: ManagementFeeError | AccountError): I18nMessage {
  // FEE-028 — the rejection carries the quantity held as of the fee's date.
  if (err.code === "ResultingQuantityNotBelowHeld") {
    return {
      key: "error.ResultingQuantityNotBelowHeld",
      vars: { held: formatQuantity(err.held_quantity) },
    };
  }
  if (err.code === "ArchivedAccount") return archivedAccountToI18n(err);
  return { key: `error.${err.code}` };
}

/**
 * F27 — Maps the holding-note error surface to an i18n key (HNO-011/020/021).
 * Both commands (`upsert_holding_note` / `delete_holding_note`) reject with the
 * BC-wide `AccountError`. Every reachable code resolves to `error.{code}`; the
 * two holding-internal codes that never reach the wire (`NegativeQuantity`,
 * `NegativeAveragePrice`) have no i18n key, so they fall back to `error.Unknown`.
 */
export function holdingNoteErrorToI18n(err: AccountError): I18nMessage {
  if (err.code === "ArchivedAccount") return archivedAccountToI18n(err);
  if (err.code === "NegativeQuantity" || err.code === "NegativeAveragePrice") {
    return { key: "error.Unknown" };
  }
  return { key: `error.${err.code}` };
}

/** F27 — a Fraction recorded alone refused: an oversell says both quantities (FRA-011). */
export function fractionErrorToI18n(err: AccountError): I18nMessage {
  return fractionRefusalToI18n(err, splitErrorToI18n);
}

/** FRA-024 — a refusal of an operation with its Fraction: an oversell says both quantities. */
export function fractionRefusalToI18n<E extends FreeSharesError | SplitError>(
  err: E,
  otherwise: (err: E) => I18nMessage,
): I18nMessage {
  if (err.code === "Oversell") {
    return {
      key: "error.Oversell",
      vars: {
        available: formatQuantity(err.available, 6),
        requested: formatQuantity(err.requested, 6),
      },
    };
  }
  return otherwise(err);
}
