import { useTranslation } from "react-i18next";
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
    <button
      type="button"
      id={`txl-transfer-${row.id}`}
      onClick={() => onOpenAccount?.(id)}
      className="block text-left text-xs text-m3-primary hover:underline cursor-pointer"
    >
      {t(key, { account: name })}
    </button>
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
