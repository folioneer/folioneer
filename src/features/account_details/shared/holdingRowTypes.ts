import type { UnrecordedSplit } from "@/bindings";
import type { StoredPerfPeriod } from "@/lib/perfPeriodStorage";
import type { I18nMessage } from "@/ui/format/i18n";
import type { StalenessLabel } from "@/ui/format/staleness";

export interface HoldingRowViewModel {
  assetId: string;
  assetName: string;
  assetReference: string;
  /** ISO 4217 currency code of the asset (MKT-023). */
  assetCurrency: string;
  quantity: string;
  /** Holding quantity as decimal text — used to pass to SellTransactionModal (SEL-010). */
  heldQuantity: string;
  averagePrice: string;
  /**
   * Current Value in the asset's currency (MKT-143): the current price × quantity, or the
   * holding's cost basis when no price is recorded and the asset is in its account's
   * currency (PRF-022A); "—" otherwise.
   */
  currentValue: string;
  /** Formatted realized P&L string (2 decimal places, SEL-042). */
  realizedPnl: string;
  /** Raw realized P&L in micro-units — used for sign-based color styling (SEL-043). */
  realizedPnlRaw: number;
  /** WOF-059 — the formatted lost part of the realized P&L, or null when it is zero. */
  realizedLost: string | null;
  /** Average price in raw micro-units, account currency — the write-off form's estimate (WOF-052). */
  averagePriceMicro: number;
  /** Always true — active holding rows can trigger the price entry modal (MKT-010). */
  canEnterPrice: boolean;
  /** Current price state — formatted price or typed diagnostic (MKT-030, MKT-032). */
  currentPrice: CurrentPriceState;
  /** ISO date of the price observation, or null when no price recorded (MKT-030). */
  currentPriceDate: string | null;
  /** Formatted unrealized P&L (2 decimal places) or "—" when not computable (MKT-032/034). */
  unrealizedPnl: string;
  /** Raw unrealized P&L in micro-units, or null when not computable (MKT-034). */
  unrealizedPnlRaw: number | null;
  /** Formatted performance % (e.g. "5.25%") or "—" when not computable (MKT-032/035). */
  performancePct: string;
  /** Windowed performance % per window (ACD-054), formatted like performancePct; "—" when the window is not computable (ACD-057), "" for the cash row. */
  periodPerformance: Record<PerformanceWindow, PerformancePctCell>;
  /** Formatted cumulative dividends received for this holding, account currency (DIV-072). Always shown ("0,00" when none). */
  dividendsReceived: string;
  /** Formatted cumulative management fees deducted for this holding, account currency (FEE-052). Always shown ("0,00" when none). */
  managementFees: string;
  /** Formatted weight of the holding in the account's Global Value (e.g. "12.34%"), or "—" when the holding has no market value or the Global Value is 0 (ACD-052). */
  weightPct: string;
  /** Formatted annual rate of the active fee schedule (e.g. "1,50%"), or null when no active schedule exists (FEE-074). */
  feeRatePct: string | null;
  /** Formatted total return % (price + dividends) or "—" when not computable (DIV-071/072). */
  totalReturnPct: string;
  /** Raw total return % in micro-units, or null when not computable — used for sign-based color styling (DIV-072). */
  totalReturnPctRaw: number | null;
  /** True when this row is the system Cash Holding (CSH-090). Drives the cash variant in HoldingRow. */
  isCash: boolean;
  /** Staleness label for the current price (MKT-140); null when no price is recorded. */
  staleness: StalenessLabel | null;
  /** MKT-207 — the current price is outdated for the asset (MKT-205). */
  priceOutdated: boolean;
  /** MKT-233 — the splits the provider reports that the account has not recorded (MKT-231). */
  unrecordedSplits: UnrecordedSplit[];
  /** MKT-222 — why this computer's last fetch did not update the price; null when it did. */
  fetchFailure: I18nMessage | null;
  /** MKT-222 — the date (`YYYY-MM-DD`) of that fetch; null with no failure. */
  fetchFailedOn: string | null;
  /** i18n key for the price source badge (MKT-142), or null when no price is recorded. */
  sourceLabel: string | null;
  /** FX-rate staleness label (FXR-090); null/absent unless a converted value is shown. */
  fxStaleness?: StalenessLabel | null;
  /** Text of the note pinned to this holding, or null when none exists (HNO-041). */
  noteText: string | null;
  /** True when the note carries a price alarm — drives the bell icon (HNO-041). */
  noteHasAlarm: boolean;
  /** True while the alarm's threshold is crossed — filled error-tone bell (HNO-030/041). */
  noteAlarmTriggered: boolean;
}

/** The five windowed returns of the period selector — every period except the since-start default (ACD-054). */
export type PerformanceWindow = Exclude<StoredPerfPeriod, "since_start">;

/** One Performance-% cell: the display string plus the raw sign source for gain/loss coloring. */
export interface PerformancePctCell {
  /** Formatted percentage (e.g. "5,25%"), "—" when not computable, "" for the cash row. */
  formatted: string;
  /** Raw micro-value driving the gain/loss color; null when not computable. */
  raw: number | null;
}

/**
 * MKT-032 — Discriminated state for the Current Price cell. When `current_price`
 * is `None`, the cell renders a typed diagnostic so the user can see _why_ a
 * price is unavailable (instead of an unannotated "—").
 *
 * - `present`: a recorded price; `formatted` holds the displayable string.
 * - `missing_ticker`: `asset_reference` is empty — adding a ticker would unlock fetch.
 * - `no_price_available`: reference is non-empty but no price recorded (provider
 *   returned N/D, or no fetch has run yet — intentionally merged per spec).
 *
 * Cash-row variant uses `{ kind: "present", formatted: "" }`; `CashHoldingRow`
 * never reads this field (renders empty cells).
 */
export type CurrentPriceState =
  | { kind: "present"; formatted: string }
  | { kind: "missing_ticker" }
  | { kind: "no_price_available" };

export interface ClosedHoldingRowViewModel {
  assetId: string;
  assetName: string;
  assetReference: string;
  /** Formatted realized P&L string (2 decimal places, ACD-049). */
  realizedPnl: string;
  /** Raw realized P&L in micro-units — used for sign-based color styling (ACD-049). */
  realizedPnlRaw: number;
  /** Formatted dividends received over the life of the position (2 decimals, DIV-073). */
  dividendsReceived: string;
  /** Raw dividends received in micro-units (DIV-073). */
  dividendsReceivedRaw: number;
  /** Formatted total revenues = realized P&L + dividends (2 decimals). */
  totalRevenues: string;
  /** Raw total revenues in micro-units — used for sign-based color styling. */
  totalRevenuesRaw: number;
  /** ISO date of last sell "YYYY-MM-DD" (ACD-049). */
  lastSoldDate: string;
}
