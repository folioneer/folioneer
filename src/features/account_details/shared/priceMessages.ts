import type {
  AssetError,
  PriceHistoryBackfillError,
  PriceHistoryBackfillOutcome,
} from "@/bindings";
import type { I18nMessage } from "@/ui/format/i18n";

/**
 * F27 — Maps any asset-price mutation error (record / update / delete /
 * get prices) to an i18n key + optional interpolation vars. Pure function:
 * no React, no useTranslation. `err` is the BC-wide `AssetError` union, so the
 * switch lists the codes these price commands can raise and falls back to a
 * generic key for any other.
 */
export function assetPriceMutationErrorToI18n(err: AssetError): I18nMessage {
  switch (err.code) {
    case "InvalidDateFormat":
      return { key: "error.InvalidDateFormat", vars: { date: err.date } };
    case "AssetNotFound":
    case "Archived":
    case "DatabaseError":
    case "PriceNotFound":
    case "NotPositive":
    case "PriceOutOfRange":
    case "NonFinite":
    case "DateInFuture":
      return { key: `error.${err.code}` };
    default:
      return { key: "error.Unknown" };
  }
}

/**
 * F27 — Maps the AssetError variants reachable by the typed-by-hand toggle
 * commands (MKT-156) to an i18n key. The reachable codes
 * are `AssetNotFound`, `CashAssetNotEditable`, `DatabaseError`; other
 * `AssetError` variants cannot be produced by `block_asset_price_refresh` /
 * `unblock_asset_price_refresh` so they map to a generic key.
 */
export function priceRefreshBlockedErrorToI18n(err: AssetError): I18nMessage {
  switch (err.code) {
    case "AssetNotFound":
    case "CashAssetNotEditable":
    case "DatabaseError":
      return { key: `error.${err.code}` };
    default:
      return { key: "error.Unknown" };
  }
}

/**
 * MKT-196 — Maps the `backfill_holding_price_history` rejections to i18n keys: the
 * backfill's own causes under `mkt.backfill.error`, the shared ones under `error`.
 */
export function priceHistoryBackfillErrorToI18n(err: PriceHistoryBackfillError): I18nMessage {
  switch (err.code) {
    case "AssetNeverHeld":
    case "PriceRefreshBlocked":
    case "TickerNotResolved":
    case "ProviderUnreachable":
      return { key: `mkt.backfill.error.${err.code}` };
    case "NoExternalProvider":
    case "AccountNotFound":
    case "AssetNotFound":
    case "CashAssetNotEditable":
    case "Archived":
    case "DatabaseError":
      return { key: `error.${err.code}` };
    default:
      return { key: "error.Unknown" };
  }
}

/** MKT-197 — the snackbar message for a backfill that succeeded. */
export function priceHistoryBackfillOutcomeToMessage(
  outcome: PriceHistoryBackfillOutcome,
): I18nMessage & { variant: "success" | "info" } {
  if (outcome.written === 0) {
    return { key: "mkt.backfill.nothing_missing", variant: "info" };
  }
  return {
    key: "mkt.backfill.success",
    vars: { written: outcome.written, already_priced: outcome.already_priced },
    variant: "success",
  };
}
