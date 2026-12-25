import type { ThresholdDirection, UnrecordedSplit } from "@/bindings";

export type ModalTarget = {
  accountName: string;
  assetId: string;
  assetName: string;
  assetCurrency: string;
  showExchangeRate: boolean;
};

export type SellTarget = ModalTarget & {
  /** The asset's reference, named by a refusal for lack of units (SEL-021). */
  assetReference: string;
  holdingQuantity: string;
};

/** The holding a stock split rescales (SPL-061). */
export type SplitTarget = {
  assetId: string;
  assetName: string;
  /** MKT-233 — an unrecorded split the form opens filled with: its date and ratio. */
  prefill?: { date: string; new: number; old: number };
  /** MKT-235 — the holding's reported splits marked as handled in the account; none when
   *  correcting a split. */
  markedSplits?: UnrecordedSplit[];
};

/** The holding a Fraction recorded alone is sold from (FRA-010). */
export type FractionTarget = {
  assetId: string;
  assetName: string;
};

/** The holding a note is pinned to; `existing` prefills the modal when a note is already stored (HNO-020/042). */
export type HoldingNoteTarget = {
  assetId: string;
  assetName: string;
  /** ISO 4217 currency of the asset — labels the threshold-price field (HNO-031). */
  assetCurrency: string;
  /** The stored note, or null when creating a new one (HNO-042). */
  existing: {
    text: string;
    /** Alarm threshold in asset-currency micros, or null when no alarm (HNO-011). */
    thresholdPrice: number | null;
    thresholdDirection: ThresholdDirection | null;
  } | null;
};

/** An asset that can have paid into the account: a position held, or a closed one. */
export interface PayingAsset {
  assetId: string;
  assetName: string;
  assetCurrency: string;
}

/** A holding a price can be recorded against — active, non-cash (MKT-010/011). */
export interface PriceableAsset {
  assetId: string;
  assetName: string;
  assetCurrency: string;
}

/** The holding a write-off takes a quantity out of (WOF-050/051). */
export type WriteOffTarget = {
  assetId: string;
  assetName: string;
  assetReference: string;
  /** Quantity held today, decimal text — the form's line and its pre-check (WOF-053). */
  heldQuantity: string;
  /** Average price in account currency, micro-units — the form's estimate (WOF-052). */
  averagePriceMicro: number;
};

/** The holding a transfer moves out of its account (TRF-050/051). */
export type TransferTarget = WriteOffTarget & {
  /** The sending account's name and currency (TRF-051, TRF-052). */
  accountName: string;
  accountCurrency: string;
};

/** The cash a cash transfer moves out of its account (#619, window.md § cash-transfer-form). */
export interface CashTransferTarget {
  /** Cash held today, decimal text. */
  heldCash: string;
  /** The sending account's name and currency. */
  accountName: string;
  accountCurrency: string;
}

/** An account a transfer can reach: another account of the portfolio (TRF-051). */
export interface TransferDestination {
  id: string;
  name: string;
  currency: string;
}

/** #515 (the validated mock), CBM-034 — the holding whose lots the dialog shows. */
export interface HoldingLotsTarget {
  assetId: string;
  assetName: string;
  /** Units held, formatted. */
  quantity: string;
  /** What they cost, formatted, in `currency`. */
  costBasis: string;
  currency: string;
}
