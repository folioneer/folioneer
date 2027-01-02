import { quoting, type ShownText } from "@/lib/shownFigures";
import type { I18nMessage } from "@/ui/format/i18n";
import { type TransactionRowViewModel, transactionTypeKey } from "./presenter";

/** The other account of a transfer, or the other asset of a share exchange. */
function otherSide(row: TransactionRowViewModel): I18nMessage | null {
  if (row.transferAccount) {
    const key = row.type === "TransferIn" ? "from" : "to";
    return { key: `transaction.delete_named_${key}`, vars: { name: row.transferAccount.name } };
  }
  if (!row.shareExchangeAsset) return null;
  const vars = { name: row.shareExchangeAsset.name };
  if (!row.shareExchangeSpinOff) return { key: "transaction.delete_named_for", vars };
  const key = row.type === "ShareExchangeReceived" ? "from" : "to";
  return { key: `transaction.delete_named_${key}`, vars };
}

/** What is said of a transaction about to be deleted, each line a list of parts. */
export interface DeletedTransaction {
  name: (string | I18nMessage)[];
  details: ShownText;
}

/**
 * #1602 — the transaction a deletion is asked for: its kind, its asset and its other side, then
 * its date and its figures.
 */
export function deletedTransaction(
  row: TransactionRowViewModel,
  currency: string | undefined,
  formattedDate: string,
): DeletedTransaction {
  const other = otherSide(row);
  const { quantity, amount } = row.deletedFigures ?? { quantity: null, amount: null };
  // SHX-020A — a spin-off's given side has no quantity.
  const units = row.shareExchangeSpinOff && row.type === "ShareExchangeGiven" ? null : quantity;
  return {
    name: [{ key: transactionTypeKey(row) }, row.assetName, ...(other ? [other] : [])],
    details: quoting((written) =>
      [
        formattedDate,
        ...(units ? [written(units)] : []),
        ...(amount ? [`${amount} ${currency ?? ""}`.trim()] : []),
      ].join(" · "),
    ),
  };
}
