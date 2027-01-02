import type { AccountError, HoldingDetail, HoldingLot } from "@/bindings";
import { exactWhenCut, formatAmount, formatQuantity } from "@/lib/shownFigures";
import { formatIsoDateNumeric } from "@/ui/format/date";
import type { I18nMessage } from "@/ui/format/i18n";
import type { HoldingLotsTarget } from "../shared/types";

/** #515 (the validated mock), CBM-034 — one lot as the dialog shows it. */
export interface LotRow {
  key: string;
  acquiredOn: string;
  quantity: string;
  cost: string;
  remaining: string;
  /** NUM-014 — the whole of a quantity shown cut. */
  exactQuantity: string | null;
  exactRemaining: string | null;
  /** Taken whole: shown dimmed. */
  spent: boolean;
  /** Free shares or interest: named beside its date. */
  free: boolean;
}

/** #515 (the validated mock), CBM-034 — the lots, oldest first, as the dialog shows them. */
export function toLotRows(lots: HoldingLot[], locale: string): LotRow[] {
  return lots.map((lot, index) => ({
    key: `${lot.acquired_on}-${index}`,
    acquiredOn: formatIsoDateNumeric(lot.acquired_on, locale),
    quantity: formatQuantity(lot.quantity),
    cost: formatAmount(lot.cost),
    remaining: formatQuantity(lot.remaining),
    exactQuantity: exactWhenCut(lot.quantity),
    exactRemaining: exactWhenCut(lot.remaining),
    spent: Number(lot.remaining) === 0,
    free: lot.free,
  }));
}

/** #515 (the validated mock) — the holding the dialog opens on, its figures formatted. */
export function toLotsTarget(holding: HoldingDetail, currency: string): HoldingLotsTarget {
  return {
    assetId: holding.asset_id,
    assetName: holding.asset_name,
    quantity: formatQuantity(holding.quantity),
    exactQuantity: exactWhenCut(holding.quantity),
    costBasis: formatAmount(holding.cost_basis),
    currency,
  };
}

/** CBM-034 — why the lots could not be read. */
export function lotsErrorToI18n(err: AccountError): I18nMessage {
  return err.code === "AccountNotFound" || err.code === "DatabaseError"
    ? { key: `error.${err.code}` }
    : { key: "error.Unknown" };
}
