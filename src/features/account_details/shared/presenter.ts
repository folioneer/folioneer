import type {
  AssetPriceSource,
  ClosedHoldingDetail,
  HoldingDetail,
  HoldingPeriodPerformance,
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
import type { StoredPerfPeriod } from "@/lib/perfPeriodStorage";
import { todayIso } from "@/ui/format/date";
import type {
  ClosedHoldingRowViewModel,
  CurrentPriceState,
  HoldingRowViewModel,
  PerformancePctCell,
  PerformanceWindow,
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

function formatPerformancePctCell(valueMicroPercent: number | null): PerformancePctCell {
  return {
    formatted: valueMicroPercent !== null ? `${microToFormatted(valueMicroPercent, 2)}%` : DASH,
    raw: valueMicroPercent,
  };
}

/** ACD-054 — the windowed returns, each formatted through the performance-% pipeline. */
function toPeriodPerformance(
  periodPerformance: HoldingPeriodPerformance,
): Record<PerformanceWindow, PerformancePctCell> {
  return {
    ytd: formatPerformancePctCell(periodPerformance.ytd),
    one_year: formatPerformancePctCell(periodPerformance.one_year),
    two_years: formatPerformancePctCell(periodPerformance.two_years),
    five_years: formatPerformancePctCell(periodPerformance.five_years),
    ten_years: formatPerformancePctCell(periodPerformance.ten_years),
  };
}

// Cash-row variant: the Performance % cell renders blank regardless of the
// selected window, mirroring performancePct's empty string (CSH-090, ACD-054).
const CASH_PERFORMANCE_CELL: PerformancePctCell = { formatted: "", raw: null };
const CASH_PERIOD_PERFORMANCE: Record<PerformanceWindow, PerformancePctCell> = {
  ytd: CASH_PERFORMANCE_CELL,
  one_year: CASH_PERFORMANCE_CELL,
  two_years: CASH_PERFORMANCE_CELL,
  five_years: CASH_PERFORMANCE_CELL,
  ten_years: CASH_PERFORMANCE_CELL,
};

/**
 * ACD-054 — the Performance-% cell for the selected period: "since_start" keeps
 * the existing since-inception figure (colored by the unrealized-P&L sign,
 * MKT-035); the windowed periods read the matching Simple Dietz return.
 */
export function selectPerformanceCell(
  row: HoldingRowViewModel,
  period: StoredPerfPeriod,
): PerformancePctCell {
  if (period === "since_start") {
    return { formatted: row.performancePct, raw: row.unrealizedPnlRaw };
  }
  return row.periodPerformance[period];
}

/** ACD-057 — a windowed period whose return has no figure, which the cell explains on hover. */
export function hasNoPeriodFigure(row: HoldingRowViewModel, period: StoredPerfPeriod): boolean {
  return period !== "since_start" && row.periodPerformance[period].raw === null;
}

/** ACD-054 — i18n key for the Performance-% column header, reflecting the selected period. */
export function performanceColumnKey(period: StoredPerfPeriod): string {
  return period === "since_start"
    ? "account_details.column_performance_pct"
    : `account_details.column_performance_pct_${period}`;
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
      periodPerformance: CASH_PERIOD_PERFORMANCE,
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
    periodPerformance: toPeriodPerformance(detail.period_performance),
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
