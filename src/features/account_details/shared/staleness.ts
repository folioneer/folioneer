import { formatStalenessLabel, type StalenessLabel } from "@/ui/format/staleness";

/**
 * MKT-140 — i18n descriptor for the staleness of the current price, via the
 * shared `formatStalenessLabel` with the price-specific `mkt.staleness_*` keys.
 */
export function formatStaleness(
  currentPriceDate: string | null,
  today: Date,
): StalenessLabel | null {
  return formatStalenessLabel(currentPriceDate, today, {
    today: "mkt.staleness_today",
    daysAgo: "mkt.staleness_days_ago",
  });
}

/**
 * FXR-090 — Staleness label for the FX rate used to value a foreign holding in
 * the account currency. `null` when no FX rate date is present (same-currency,
 * no usable rate, or cash). Emits the `currency.rate_staleness_*` i18n keys
 * shared with the currency feature (key strings only — no cross-feature import).
 */
export function formatFxStaleness(fxRateDate: string | null, today: Date): StalenessLabel | null {
  return formatStalenessLabel(fxRateDate, today, {
    today: "currency.rate_staleness_today",
    daysAgo: "currency.rate_staleness_days_old",
  });
}
