import type { Transaction } from "@/bindings";
import { isCashAsset } from "@/lib/cashAsset";
import { decimalToMicro } from "@/lib/microUnits";
import { formatAmount } from "@/lib/shownFigures";

/**
 * FSD-050 / FEE-055 / SPL-060 / INT-030 / WOF-057 — whether a type moves units and no money: a
 * journal shows no unit price and no amount for it.
 */
export function movesNoMoney(type: string): boolean {
  return ["FreeShares", "ManagementFee", "Split", "Interest", "WriteOff"].includes(type);
}

/** The figures the question before a deletion gives of a transaction. */
export interface DeletedFigures {
  /**
   * The units of a part of a transfer or of a share exchange; null for any other, and for cash
   * whose amount is given: a Cash Asset's quantity is its amount. Decimal text.
   */
  quantity: string | null;
  /** In the account's currency; null where the journal shows none. */
  amount: string | null;
}

const EXCHANGED = ["ShareExchangeGiven", "ShareExchangeReceived"];

/** In micro-units. Interest on cash is the cash it credits (INT, TXL-060). */
function amountOf(tx: Transaction): number | null {
  if (tx.transaction_type === "Interest" && isCashAsset(tx.asset_id)) {
    return decimalToMicro(tx.quantity);
  }
  return movesNoMoney(tx.transaction_type) ? null : tx.total_amount;
}

export function deletedFigures(tx: Transaction): DeletedFigures {
  // A part of a transfer, its fee in units included, goes with the whole transfer.
  const moved = tx.transfer_id != null || EXCHANGED.includes(tx.transaction_type);
  const amount = amountOf(tx);
  const givenAsAmount = isCashAsset(tx.asset_id) && amount !== null;
  return {
    quantity: moved && !givenAsAmount ? tx.quantity : null,
    amount: amount === null ? null : formatAmount(amount),
  };
}
