import type { JournalOperation, Transaction, WriteOffReason } from "@/bindings";
import { isCashAsset } from "@/lib/cashAsset";
import { decimalToMicro } from "@/lib/microUnits";
import {
  exactWhenCut,
  formatAmount,
  formatFactor,
  formatPrice,
  formatQuantity,
  formatRate,
} from "@/lib/shownFigures";
import type { I18nMessage } from "@/ui/format/i18n";
import { type DeletedFigures, deletedFigures } from "./deletedFigures";

/** FRA-052 — the operation a journal line shares, as the delete dialog names it. */
export interface RowOperation {
  groupId: string;
  lines: number;
  /** The operation's first line: its type, asset name and date. */
  type: string;
  assetName: string;
  date: string;
  /** SHX-052A — the first line is a part of a spin-off, named as the journal names it. */
  spinOff: boolean;
}

/** Display-ready shape for a transaction row. */
export interface TransactionRowViewModel {
  id: string;
  accountId: string;
  assetId: string;
  assetName: string;
  accountName: string;
  /** Transaction type label (e.g. "Purchase"). */
  type: string;
  /** WOF-057 — a write-off's reason, read with its type; null or undefined for other types. */
  writeOffReason?: WriteOffReason | null;
  /**
   * TRF-056 — for a part of a transfer, the transfer's other account, read with the journal;
   * null for any other row and for a part left alone (TRF-041).
   */
  transferAccount: { id: string; name: string } | null;
  /**
   * SHX-050 / #521 — for a part of a share exchange, the asset on its other side, read with the
   * journal; null or undefined for any other row.
   */
  shareExchangeAsset?: { id: string; name: string } | null;
  /** SHX-052A / #524 — a part of a spin-off, read with the journal. */
  shareExchangeSpinOff?: boolean;
  /**
   * FRA-052 / #525 — the operation this line shares with other lines, read with the journal;
   * null or undefined for a line alone.
   */
  operation?: RowOperation | null;
  date: string;
  /** As the journal shows it. */
  quantity: string;
  /** NUM-014 — the whole quantity when `quantity` is cut. */
  exactQuantity: string | null;
  /** The unit price, as the journal shows it. */
  unitPrice: string;
  /** The exchange rate, as the journal shows it. */
  exchangeRate: string;
  /** The fees, as the journal shows it. */
  fees: string;
  /** The total amount, as the journal shows it. */
  totalAmount: string;
  note: string | null;
  /** The realized P&L, as the journal shows it; null for Purchase rows (SEL-041). */
  realizedPnl: string | null;
  /** Raw realized P&L in micro-units — used for sign-based color styling (SEL-043). */
  realizedPnlRaw: number | null;
  /**
   * AGT-045 — the agent session that recorded the row (account-wide journal only); null or
   * undefined for a transaction the owner typed.
   */
  recordedBy?: { agent: string; sessionStartedAt: string } | null;
  /** IMP-054 — a deposit an account import added to fund a purchase. */
  addedDeposit?: boolean;
  /**
   * Bank-statement cash columns (account-wide journal only; undefined elsewhere).
   * `cashOut`/`cashIn` are the formatted debit/credit for this row (empty string when
   * the type moves no cash); `balance` is the running cash balance after this row.
   */
  cashOut?: string;
  cashIn?: string;
  balance?: string;
  /** #1602 — what the question before its deletion gives; none for a row built without it. */
  deletedFigures?: DeletedFigures;
}

/**
 * SPL-060 — a split row shows its factor as a "×N" ratio label in the quantity
 * column, with the micro-scaled factor rendered as a trimmed decimal
 * (20_000_000 → "×20", 1_500_000 → "×1.5", 100_000 → "×0.1").
 */
function formatSplitFactorLabel(factorMicros: number): string {
  return `×${formatFactor(factorMicros)}`;
}

/**
 * NUM-014 — a journal row's quantity: an amount for money — a dividend, a return of capital,
 * a Cash Asset —, a quantity for the rest, its exact value apart when it is cut.
 */
function journalQuantity(
  tx: Transaction,
): Pick<TransactionRowViewModel, "quantity" | "exactQuantity"> {
  const shown = (quantity: string) => ({ quantity, exactQuantity: null });
  if (tx.transaction_type === "Split") {
    return shown(formatSplitFactorLabel(tx.split_factor ?? decimalToMicro(tx.quantity)));
  }
  if (tx.transaction_type === "ReturnOfCapital") {
    return shown(formatAmount(tx.received_amount ?? decimalToMicro(tx.quantity)));
  }
  if (tx.transaction_type === "Dividend" || isCashAsset(tx.asset_id)) {
    return shown(formatAmount(tx.dividend_amount ?? decimalToMicro(tx.quantity)));
  }
  return { quantity: formatQuantity(tx.quantity), exactQuantity: exactWhenCut(tx.quantity) };
}

/**
 * Maps a raw Transaction + contextual names to a display-ready ViewModel (TRX-024).
 */
export function toTransactionRow(
  tx: Transaction,
  assetName: string,
  accountName: string,
  transferAccount: { id: string; name: string } | null = null,
): TransactionRowViewModel {
  return {
    id: tx.id,
    accountId: tx.account_id,
    assetId: tx.asset_id,
    assetName,
    accountName,
    type: tx.transaction_type,
    writeOffReason: tx.write_off_reason ?? null,
    transferAccount: tx.transfer_id ? transferAccount : null,
    date: tx.date,
    ...journalQuantity(tx),
    unitPrice: formatPrice(tx.unit_price),
    exchangeRate: formatRate(tx.exchange_rate),
    fees: formatAmount(tx.fees),
    totalAmount: formatAmount(tx.total_amount),
    note: tx.note ?? null,
    realizedPnl: tx.realized_pnl != null ? formatAmount(tx.realized_pnl) : null,
    realizedPnlRaw: tx.realized_pnl ?? null,
    deletedFigures: deletedFigures(tx),
  };
}

/**
 * Formats the bank-statement cash cells for a journal row (account-wide journal).
 * Takes raw micro-unit values — `null` debit/credit means the type moves no cash and
 * renders an empty cell. Keeps all micro→display formatting in the presenter (F5); the
 * running-balance arithmetic itself stays in the hook.
 */
export function toCashStatementCells(input: {
  debitMicros: number | null;
  creditMicros: number | null;
  balanceMicros: number;
}): { cashOut: string; cashIn: string; balance: string } {
  return {
    cashOut: input.debitMicros != null ? formatAmount(input.debitMicros) : "",
    cashIn: input.creditMicros != null ? formatAmount(input.creditMicros) : "",
    balance: formatAmount(input.balanceMicros),
  };
}

/**
 * TRF-056 — the line under a part of a transfer's type, naming the other account; null for a
 * row that is no part of a transfer or a part left alone.
 */
export function transferLineKey(row: TransactionRowViewModel): string | null {
  if (!row.transferAccount) return null;
  switch (row.type) {
    case "TransferOut":
      return "transfer.to_account";
    case "TransferIn":
      return "transfer.from_account";
    case "WriteOff":
      return "transfer.part_of_transfer_to";
    default:
      return null;
  }
}

/**
 * #521 (window.md § share-exchange-form) — the line under a part of a share exchange's type,
 * naming the asset on its other side (SHX-050); null for any other row.
 */
export function shareExchangeLineKey(row: TransactionRowViewModel): string | null {
  if (!row.shareExchangeAsset) return null;
  if (row.shareExchangeSpinOff) {
    // #524 — a spin-off's parts.
    if (row.type === "ShareExchangeGiven") return "share_exchange.line_spin_off_given";
    if (row.type === "ShareExchangeReceived") return "share_exchange.line_spin_off_received";
  }
  switch (row.type) {
    case "ShareExchangeGiven":
      return "share_exchange.line_given";
    case "ShareExchangeCash":
      return "share_exchange.line_cash";
    case "ShareExchangeReceived":
      return "share_exchange.line_received";
    default:
      return null;
  }
}

/**
 * #524 — the key of a row's type: a spin-off's parts read as a spin-off, every other row by
 * its type.
 */
export function transactionTypeKey(
  row: Pick<TransactionRowViewModel, "type" | "shareExchangeSpinOff">,
): string {
  if (row.shareExchangeSpinOff && row.type === "ShareExchangeGiven") {
    return "transaction.type_spinoffgiven";
  }
  if (row.shareExchangeSpinOff && row.type === "ShareExchangeReceived") {
    return "transaction.type_spinoffreceived";
  }
  return `transaction.type_${row.type.toLowerCase()}`;
}

/**
 * FRA-041 / FRA-052 — a line of an operation of several lines: the dialog offers the line or
 * the whole operation, the operation named by its first line — its type's label, translated
 * by the caller as `operation`, which also formats the date.
 */
export function operationDeleteMessage(
  operation: RowOperation,
  formattedDate: string,
): I18nMessage & { typeKey: string } {
  return {
    key: "transaction.delete_operation_message",
    // SHX-052A — named as the journal names its first line.
    typeKey: transactionTypeKey({ type: operation.type, shareExchangeSpinOff: operation.spinOff }),
    vars: {
      lines: String(operation.lines),
      asset: operation.assetName,
      date: formattedDate,
    },
  };
}

/**
 * TRF-057 / SHX-040 / TXL-040 — the confirmation of a deletion: a part of a transfer or of a
 * share exchange removes it whole.
 */
export function deleteConfirmKey(row: TransactionRowViewModel | undefined): string {
  if (row?.transferAccount) return "transfer.delete_confirm_message";
  if (row?.shareExchangeSpinOff) return "share_exchange.delete_confirm_spin_off";
  if (row?.type.startsWith("ShareExchange")) return "share_exchange.delete_confirm_message";
  return "transaction.delete_confirm_message";
}

/** FRA-052 — a line's operation as the delete dialog names it; none for a line alone. */
export function rowOperation(
  groupId: string | null,
  operation: JournalOperation | undefined,
  assets: { id: string; name: string }[],
): RowOperation | null {
  if (!groupId || !operation) return null;
  return {
    groupId,
    lines: operation.lines,
    type: operation.transaction_type,
    assetName: assets.find((a) => a.id === operation.asset_id)?.name ?? operation.asset_id,
    date: operation.date,
    spinOff: operation.spin_off,
  };
}
