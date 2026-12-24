import type { OutdatedHoldingPrice } from "@/bindings";
import { microToFormatted } from "@/lib/microUnits";
import { formatIsoDateMedium } from "@/ui/format/date";
import { formatStalenessLabel, type StalenessLabel } from "@/ui/format/staleness";

/** One line of the list of outdated prices, ready to show. */
export interface OutdatedPriceRow {
  accountId: string;
  assetId: string;
  accountName: string;
  assetName: string;
  /** In the account's currency; a dash when no usable rate converts it (FXR-034A). */
  value: string;
  /** The day the latest price was observed, in the window's language. */
  priceDate: string;
  /** How many days ago that was. */
  age: StalenessLabel | null;
}

/** MKT-209 — an outdated price as its line shows it, on `today` (`YYYY-MM-DD`). */
export function toOutdatedPriceRow(
  price: OutdatedHoldingPrice,
  language: string,
  today: string,
): OutdatedPriceRow {
  return {
    accountId: price.account_id,
    assetId: price.asset_id,
    accountName: price.account_name,
    assetName: price.asset_name,
    value: price.value === null ? "—" : `${microToFormatted(price.value, 2)} ${price.currency}`,
    priceDate: formatIsoDateMedium(price.price_date, language),
    age: formatStalenessLabel(price.price_date, new Date(`${today}T12:00:00`), {
      today: "mkt.staleness_today",
      daysAgo: "mkt.staleness_days_ago",
    }),
  };
}
