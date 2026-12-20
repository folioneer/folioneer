import { useTranslation } from "react-i18next";
import { LinkButton } from "@/ui/components/button/LinkButton";
import {
  shareExchangeLineKey,
  type TransactionRowViewModel,
  transferLineKey,
} from "../shared/presenter";

/**
 * TRF-056 — under a part of a transfer's type, the other account, drawn from the transfer and
 * never stored as a note; its name opens that account.
 */
export function TransferLine({
  row,
  onOpenAccount,
}: {
  row: TransactionRowViewModel;
  onOpenAccount?: (accountId: string) => void;
}) {
  const { t } = useTranslation();
  const key = transferLineKey(row);
  if (!key || !row.transferAccount) return null;
  const { id, name } = row.transferAccount;
  return (
    <LinkButton
      id={`txl-transfer-${row.id}`}
      onClick={() => onOpenAccount?.(id)}
      className="block cursor-pointer text-left text-xs"
    >
      {t(key, { account: name })}
    </LinkButton>
  );
}

/**
 * #521 (window.md § share-exchange-form) — under a part of a share exchange's type, the asset
 * on its other side (SHX-050), drawn from the exchange and never stored as a note.
 */
export function ShareExchangeLine({ row }: { row: TransactionRowViewModel }) {
  const { t } = useTranslation();
  const key = shareExchangeLineKey(row);
  if (!key || !row.shareExchangeAsset) return null;
  return (
    <span id={`txl-share-exchange-${row.id}`} className="block text-xs text-m3-primary">
      {t(key, { asset: row.shareExchangeAsset.name })}
    </span>
  );
}

/** #1226's mock — a transaction's note, under it and over the whole width of the table. */
export function NoteRow({ id, note, columns }: { id: string; note: string; columns: number }) {
  return (
    <tr className="border-b border-m3-outline/5">
      <td id={`txl-note-${id}`} colSpan={columns} className="px-6 pb-2">
        <p className="max-w-5xl whitespace-pre-line text-xs leading-4 italic text-m3-on-surface-variant">
          {note}
        </p>
      </td>
    </tr>
  );
}
