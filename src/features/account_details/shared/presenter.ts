import type {
  AssetPriceSource,
  ClosedHoldingDetail,
  HoldingDetail,
  PriceFetchFailure,
  Transaction,
  TransferView,
} from "@/bindings";
import { isCashAsset } from "@/lib/cashAsset";
import {
  decimalToMicro,
  formatQuantity,
  microPerUnit,
  microToFormatted,
  microToFormattedPrice,
} from "@/lib/microUnits";
import { todayIso } from "@/ui/format/date";
import type {
  ClosedHoldingRowViewModel,
  CurrentPriceState,
  HoldingRowViewModel,
} from "./holdingRowTypes";
import { formatFxStaleness, formatStaleness } from "./staleness";
import type { PriceableAsset } from "./types";

export { type AccountSummaryViewModel, toAccountSummary } from "./accountSummaryPresenter";

const DASH = "—";

/**
 * MKT-032 — Derives the Current Price cell state from a holding's data.
 * Pure function: no i18n; price formatting delegates to `microToFormattedPrice`.
 */
function derivePriceState(detail: HoldingDetail): CurrentPriceState {
  if (detail.current_price !== null) {
    return { kind: "present", formatted: microToFormattedPrice(detail.current_price) };
  }
  if (detail.asset_reference.trim() === "") {
    return { kind: "missing_ticker" };
  }
  return { kind: "no_price_available" };
}

/**
 * MKT-141 / MKT-142 — Maps an AssetPriceSource to its i18n label key, or null when source is null.
 */
export function formatSource(source: AssetPriceSource | null): string | null {
  if (source === null) return null;
  switch (source) {
    case "Manual":
      return "mkt.source_manual";
    case "YahooFinance":
      return "mkt.source_yahoo";
    case "Agent":
      return "mkt.source_agent";
  }
}

/**
 * MKT-011 — the active non-cash holdings selectable when recording a price, in
 * the shape the price modal's asset combobox consumes.
 */
export function toPriceableAssets(holdings: HoldingRowViewModel[]): PriceableAsset[] {
  return holdings
    .filter((h) => h.canEnterPrice)
    .map((h) => ({
      assetId: h.assetId,
      assetName: h.assetName,
      assetCurrency: h.assetCurrency,
    }));
}

/**
 * ACD-052 — the backend's weight of a holding in the account's Global Value
 * (micro-percent), formatted with 2 decimals; "—" when it has none.
 */
function formatWeightPct(weightPctMicros: number | null): string {
  return weightPctMicros === null ? DASH : `${microToFormatted(weightPctMicros, 2)}%`;
}

export function toHoldingRow(
  detail: HoldingDetail,
  today: string = todayIso(),
): HoldingRowViewModel {
  const readOn = new Date(`${today}T00:00:00`);
  const isCash = isCashAsset(detail.asset_id);
  if (isCash) {
    // Cash row variant (CSH-090/091): no cost basis, average price, realized PnL or
    // market-price columns — those cells render blank in the table. Quantity is the
    // running cash balance, formatted to 2 decimals like an amount.
    return {
      assetId: detail.asset_id,
      assetName: detail.asset_name,
      assetReference: detail.asset_reference,
      assetCurrency: detail.asset_currency,
      quantity: microToFormatted(decimalToMicro(detail.quantity), 2),
      heldQuantity: detail.quantity,
      averagePrice: "",
      averagePriceMicro: 0,
      currentValue: "",
      realizedPnl: "",
      realizedPnlRaw: 0,
      realizedLost: null,
      canEnterPrice: false,
      currentPrice: { kind: "present", formatted: "" },
      currentPriceDate: null,
      unrealizedPnl: "",
      unrealizedPnlRaw: null,
      performancePct: "",
      dividendsReceived: "",
      managementFees: "",
      weightPct: formatWeightPct(detail.weight_pct),
      feeRatePct: null,
      totalReturnPct: "",
      totalReturnPctRaw: null,
      isCash: true,
      staleness: null,
      priceOutdated: false,
      unrecordedSplits: [],
      fetchFailure: null,
      fetchFailedOn: null,
      sourceLabel: null,
      fxStaleness: null,
      // HNO-011 — the cash line never carries a note (NoteOnCashAsset).
      noteText: null,
      noteHasAlarm: false,
      noteAlarmTriggered: false,
    };
  }
  return {
    assetId: detail.asset_id,
    assetName: detail.asset_name,
    assetReference: detail.asset_reference,
    assetCurrency: detail.asset_currency,
    quantity: formatQuantity(detail.quantity),
    heldQuantity: detail.quantity,
    averagePrice: microToFormattedPrice(detail.average_price),
    averagePriceMicro: detail.average_price,
    // MKT-143 — the backend's current value, asset currency: current price × quantity, or
    // the holding's cost basis when no price is recorded and the asset is in its account's
    // currency (PRF-022A).
    currentValue: detail.current_value !== null ? microToFormatted(detail.current_value, 2) : DASH,
    realizedPnl: microToFormatted(detail.realized_pnl, 2),
    realizedPnlRaw: detail.realized_pnl,
    realizedLost: detail.realized_lost !== 0 ? microToFormatted(detail.realized_lost, 2) : null,
    canEnterPrice: true,
    currentPrice: derivePriceState(detail),
    currentPriceDate: detail.current_price_date,
    unrealizedPnl:
      detail.unrealized_pnl !== null ? microToFormatted(detail.unrealized_pnl, 2) : DASH,
    unrealizedPnlRaw: detail.unrealized_pnl,
    performancePct:
      detail.performance_pct !== null ? `${microToFormatted(detail.performance_pct, 2)}%` : DASH,
    dividendsReceived: microToFormatted(detail.dividends_received, 2),
    managementFees: microToFormatted(detail.management_fees, 2),
    weightPct: formatWeightPct(detail.weight_pct),
    // FEE-074 — annual rate of the active fee schedule, shown next to the fees.
    feeRatePct:
      detail.fee_rate_percent_micros !== null
        ? `${microToFormatted(detail.fee_rate_percent_micros, 2)}%`
        : null,
    totalReturnPct:
      detail.total_return_pct !== null ? `${microToFormatted(detail.total_return_pct, 2)}%` : DASH,
    totalReturnPctRaw: detail.total_return_pct,
    isCash: false,
    staleness: formatStaleness(detail.current_price_date, readOn),
    priceOutdated: detail.price_outdated,
    unrecordedSplits: detail.unrecorded_splits,
    fetchFailure: null,
    fetchFailedOn: null,
    sourceLabel: formatSource(detail.current_price_source),
    // FXR-090 — staleness of the FX rate used to value this holding; null for
    // same-currency / no-rate holdings (fx_rate_date is None).
    fxStaleness: formatFxStaleness(detail.fx_rate_date, readOn),
    // HNO-041 — note line under the asset name; the alarm fields come as a pair
    // (both or neither, HNO-011), so the threshold alone signals an alarm.
    noteText: detail.note_text,
    noteHasAlarm: detail.note_threshold_price !== null,
    noteAlarmTriggered: detail.note_alarm_triggered,
  };
}

export function toClosedHoldingRow(detail: ClosedHoldingDetail): ClosedHoldingRowViewModel {
  return {
    assetId: detail.asset_id,
    assetName: detail.asset_name,
    assetReference: detail.asset_reference,
    realizedPnl: microToFormatted(detail.realized_pnl, 2),
    realizedPnlRaw: detail.realized_pnl,
    dividendsReceived: microToFormatted(detail.dividends_received, 2),
    dividendsReceivedRaw: detail.dividends_received,
    totalRevenues: microToFormatted(detail.realized_pnl + detail.dividends_received, 2),
    totalRevenuesRaw: detail.realized_pnl + detail.dividends_received,
    lastSoldDate: detail.last_sold_date,
  };
}

/**
 * MKT-222 — the row with the reason this computer's last fetch gave for not updating its
 * price, when it gave one.
 */
export function withFetchFailure(
  row: HoldingRowViewModel,
  failure: PriceFetchFailure | undefined,
): HoldingRowViewModel {
  if (!failure) return row;
  return {
    ...row,
    fetchFailure: { key: `mkt.fetch_failure.${failure.reason}` },
    fetchFailedOn: failure.failed_at.slice(0, 10),
  };
}

/**
 * TRF-057 — a transfer's average price as its edit form shows it: the transfer out's own,
 * the cost it moved over the quantity it took, the quantity received.
 */
export function transferAveragePriceMicro(transfer: TransferView): number {
  return microPerUnit(transfer.cost, transfer.quantity_received);
}

/**
 * WOF-058 — the average price a recorded write-off left at: the cost it took out over its
 * quantity, micro-units, rounded down; 0 for no quantity.
 */
export function writeOffAveragePriceMicro(tx: Transaction): number {
  return microPerUnit(-(tx.realized_pnl ?? 0), tx.quantity);
}
