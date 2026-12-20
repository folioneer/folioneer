import { Bot, FilePlus, Pencil, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import { IconButton } from "@/ui/components/button/IconButton";
import { SortIcon } from "@/ui/components/SortIcon";
import { formatIsoDateNumeric, formatIsoDateTime } from "@/ui/format/date";
import {
  shareExchangeLineKey,
  type TransactionRowViewModel,
  transactionTypeKey,
  transferLineKey,
} from "../shared/presenter";

interface TransactionTableProps {
  /** Already-sorted rows to render. */
  rows: TransactionRowViewModel[];
  sortDirection: "asc" | "desc";
  onToggleSort: () => void;
  /** Show an Asset column — used by the account-wide journal where rows span assets. */
  showAssetColumn?: boolean;
  /**
   * Bank-statement mode: replace the single Total Amount column with Cash out /
   * Cash in / Balance (driven by each row's `cashOut`/`cashIn`/`balance`).
   */
  cashStatement?: boolean;
  onEditTransaction: (transactionId: string) => void;
  onDeleteTransaction: (transactionId: string) => void;
  /** ACC-061 — the account is archived: no row offers an edit or a deletion. */
  readOnly?: boolean;
  /** TRF-056 — open the other account of a part of a transfer. */
  onOpenAccount?: (accountId: string) => void;
}

/**
 * Presentational transaction table shared by the per-asset journal and the
 * account-wide journal. Owns no data fetching or modal state — edit/delete
 * intents bubble out via callbacks keyed by transaction id.
 */
export function TransactionTable({
  rows,
  sortDirection,
  onToggleSort,
  showAssetColumn = false,
  cashStatement = false,
  onEditTransaction,
  onDeleteTransaction,
  onOpenAccount,
  readOnly: accountReadOnly = false,
}: TransactionTableProps) {
  const { t, i18n } = useTranslation();
  // DEM-020 — in the demo, no row offers an edit or a deletion.
  const demoOpen = useAppStore(selectDemoOpen);
  const readOnly = demoOpen || accountReadOnly;

  return (
    <div className="m3-table-container flex-1">
      <table className="w-full border-collapse">
        <thead className="sticky top-0 bg-m3-surface-container z-10">
          <tr>
            <th className="m3-th">{t("transaction.column_type")}</th>
            {showAssetColumn && <th className="m3-th">{t("transaction.column_asset")}</th>}
            <th className="m3-th">
              <button
                type="button"
                id="txl-sort-date"
                onClick={onToggleSort}
                className="flex items-center cursor-pointer hover:text-m3-primary transition-colors"
              >
                {t("transaction.column_date")}
                <SortIcon active direction={sortDirection} />
              </button>
            </th>
            <th className="m3-th text-right">{t("transaction.column_quantity")}</th>
            <th className="m3-th text-right">{t("transaction.column_unit_price")}</th>
            <th className="m3-th text-right">{t("transaction.column_exchange_rate")}</th>
            <th className="m3-th text-right">{t("transaction.column_fees")}</th>
            {cashStatement ? (
              <>
                <th className="m3-th text-right">{t("transaction.column_cash_out")}</th>
                <th className="m3-th text-right">{t("transaction.column_cash_in")}</th>
                <th className="m3-th text-right">{t("transaction.column_balance")}</th>
              </>
            ) : (
              <th className="m3-th text-right">{t("transaction.column_total_amount")}</th>
            )}
            <th className="m3-th text-right">{t("transaction.column_realized_pnl")}</th>
            {cashStatement && <th className="m3-th">{t("transaction.column_recorded_by")}</th>}
            {!readOnly && <th className="m3-th">{t("transaction.column_actions")}</th>}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => {
            // FSD-050 / FEE-055 / SPL-060 / INT-030 / WOF-057 — a free-share distribution,
            // a management-fee deduction, a stock split, an interest credit or a write-off
            // moves no money: the unit-price and total-amount columns render the neutral
            // placeholder (the quantity column still shows the credited/removed
            // units, or the ×N ratio label for a split).
            const isQuantityOnly =
              row.type === "FreeShares" ||
              row.type === "ManagementFee" ||
              row.type === "Split" ||
              row.type === "Interest" ||
              row.type === "WriteOff";
            // SHX-020A — a spin-off's given side has no quantity and no unit price.
            const spinOffGiven =
              row.shareExchangeSpinOff === true && row.type === "ShareExchangeGiven";
            const moneyDash = (
              <span className="text-m3-on-surface-variant">
                {t("account_details.pnl_placeholder")}
              </span>
            );
            return (
              <tr
                key={row.id}
                id={`txl-row-${row.id}`}
                className="m3-tr"
                // #972 — a double-click opens the row's correction, as its pencil does; one on a
                // control inside the row (the transfer's account, an action) keeps its own.
                onDoubleClick={(e) => {
                  if (readOnly || (e.target as Element).closest("button, a")) return;
                  onEditTransaction(row.id);
                }}
              >
                <td id={`txl-type-${row.id}`} className="m3-td">
                  {t(transactionTypeKey(row))}
                  {/* WOF-057 — a write-off reads with its reason */}
                  {row.writeOffReason && ` · ${t(`write_off.short_reason_${row.writeOffReason}`)}`}
                  <TransferLine row={row} onOpenAccount={onOpenAccount} />
                  <ShareExchangeLine row={row} />
                </td>
                {showAssetColumn && (
                  <td id={`txl-asset-${row.id}`} className="m3-td">
                    {row.assetName}
                  </td>
                )}
                <td className="m3-td tabular-nums">
                  {formatIsoDateNumeric(row.date, i18n.language)}
                </td>
                <td id={`txl-qty-${row.id}`} className="m3-td text-right tabular-nums">
                  {spinOffGiven ? moneyDash : row.quantity}
                </td>
                <td id={`txl-unit-price-${row.id}`} className="m3-td text-right tabular-nums">
                  {isQuantityOnly || spinOffGiven ? moneyDash : row.unitPrice}
                </td>
                <td className="m3-td text-right tabular-nums">{row.exchangeRate}</td>
                <td className="m3-td text-right tabular-nums">{row.fees}</td>
                {cashStatement ? (
                  <>
                    {/* cashOut/cashIn use `||` — an empty string means "no cash this
                        side", so it falls back to the placeholder; `balance` uses `??`
                        because "0" is a meaningful value that must still render. */}
                    <td
                      id={`txl-cash-out-${row.id}`}
                      className="m3-td text-right tabular-nums text-m3-debit"
                    >
                      {row.cashOut || moneyDash}
                    </td>
                    <td
                      id={`txl-cash-in-${row.id}`}
                      className="m3-td text-right tabular-nums text-m3-credit"
                    >
                      {row.cashIn || moneyDash}
                    </td>
                    <td
                      id={`txl-balance-${row.id}`}
                      className="m3-td text-right tabular-nums font-medium"
                    >
                      {row.balance ?? moneyDash}
                    </td>
                  </>
                ) : (
                  <td
                    id={`txl-total-${row.id}`}
                    className="m3-td text-right tabular-nums font-medium"
                  >
                    {isQuantityOnly ? moneyDash : row.totalAmount}
                  </td>
                )}
                {/* SEL-041 — Realized P&L column (SEL-043: zero/null shown as placeholder) */}
                <td className="m3-td text-right tabular-nums">
                  {row.realizedPnlRaw != null && row.realizedPnlRaw !== 0 ? (
                    <span className={row.realizedPnlRaw > 0 ? "text-m3-gain" : "text-m3-loss"}>
                      {row.realizedPnl}
                    </span>
                  ) : (
                    <span className="text-m3-on-surface-variant">
                      {t("account_details.pnl_placeholder")}
                    </span>
                  )}
                </td>
                {/* AGT-045 — which agent session recorded the row; empty for the owner's own */}
                {cashStatement && (
                  <td id={`txl-recorded-by-${row.id}`} className="m3-td">
                    {/* IMP-054 — a deposit an account import added */}
                    {row.addedDeposit && (
                      <span
                        id={`txl-added-deposit-chip-${row.id}`}
                        title={t("transaction.added_deposit_hint")}
                        className="inline-flex items-center gap-1.5 max-w-36 px-2.5 py-1 rounded-full border border-m3-outline-variant text-xs text-m3-on-surface-variant"
                      >
                        <FilePlus size={12} aria-hidden="true" className="shrink-0" />
                        <span className="truncate">{t("transaction.added_deposit")}</span>
                      </span>
                    )}
                    {row.recordedBy && (
                      <span
                        id={`txl-recorded-by-chip-${row.id}`}
                        title={t("transaction.recorded_by_agent", {
                          agent: row.recordedBy.agent,
                          when: formatIsoDateTime(row.recordedBy.sessionStartedAt, i18n.language),
                        })}
                        className="inline-flex items-center gap-1.5 max-w-36 px-2.5 py-1 rounded-full border border-m3-outline-variant text-xs text-m3-on-surface-variant"
                      >
                        <Bot size={12} aria-hidden="true" className="shrink-0" />
                        <span className="truncate">{row.recordedBy.agent}</span>
                        <span className="sr-only">
                          {t("transaction.recorded_by_session", {
                            when: formatIsoDateTime(row.recordedBy.sessionStartedAt, i18n.language),
                          })}
                        </span>
                      </span>
                    )}
                  </td>
                )}
                {!readOnly && (
                  <td className="m3-td">
                    <div className="flex items-center gap-1">
                      <IconButton
                        icon={<Pencil size={16} />}
                        size="sm"
                        id={`txl-edit-${row.id}`}
                        aria-label={t("action.edit")}
                        onClick={() => onEditTransaction(row.id)}
                      />
                      <IconButton
                        icon={<Trash2 size={16} />}
                        size="sm"
                        variant="danger"
                        id={`txl-delete-${row.id}`}
                        aria-label={t("action.delete")}
                        onClick={() => onDeleteTransaction(row.id)}
                      />
                    </div>
                  </td>
                )}
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

/**
 * TRF-056 — under a part of a transfer's type, the other account, drawn from the transfer and
 * never stored as a note; its name opens that account.
 */
function TransferLine({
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
function ShareExchangeLine({ row }: { row: TransactionRowViewModel }) {
  const { t } = useTranslation();
  const key = shareExchangeLineKey(row);
  if (!key || !row.shareExchangeAsset) return null;
  return (
    <span id={`txl-share-exchange-${row.id}`} className="block text-xs text-m3-primary">
      {t(key, { asset: row.shareExchangeAsset.name })}
    </span>
  );
}
