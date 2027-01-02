import { Pencil, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { AssetPrice } from "@/bindings";
import { formatPrice } from "@/lib/shownFigures";
import { IconButton } from "@/ui/components/button/IconButton";
import { formatIsoDateNumeric } from "@/ui/format/date";
import { formatSource } from "../shared/presenter";

interface PriceHistoryTableProps {
  prices: AssetPrice[];
  /** The asset's currency. */
  currency: string;
  /** What each row offers; null for an archived asset (MKT-070A). */
  actions: {
    onEdit: (price: AssetPrice) => void;
    onDelete: (price: AssetPrice) => void;
    /** The date whose price is being deleted. */
    deletingDate: string | null;
  } | null;
}

/** MKT-071 — an asset's prices, the most recent first. */
export function PriceHistoryTable({ prices, currency, actions }: PriceHistoryTableProps) {
  const { t, i18n } = useTranslation();
  return (
    <table className="w-full border-collapse">
      <thead>
        <tr>
          <th className="m3-th text-left">{t("price_history.column_date")}</th>
          <th className="m3-th text-right">
            {t("price_history.column_price")} ({currency})
          </th>
          <th className="m3-th text-left">{t("price_history.column_source")}</th>
          {actions && <th className="m3-th" />}
        </tr>
      </thead>
      <tbody>
        {prices.map((row) => {
          const sourceLabel = formatSource(row.source);
          return (
            <tr key={row.date} className="m3-tr">
              <td className="m3-td">{formatIsoDateNumeric(row.date, i18n.language)}</td>
              <td className="m3-td text-right tabular-nums">{formatPrice(row.price)}</td>
              <td className="m3-td">
                {sourceLabel && (
                  <span className="text-[10px] uppercase tracking-wide px-1.5 py-0.5 rounded bg-m3-surface-container-highest text-m3-on-surface-variant">
                    {t(sourceLabel)}
                  </span>
                )}
              </td>
              {actions && (
                <td className="m3-td">
                  <div className="flex items-center gap-1 justify-end">
                    <IconButton
                      id={`price-history-edit-${row.date}`}
                      icon={<Pencil size={14} />}
                      size="sm"
                      aria-label={t("price_history.action_edit")}
                      onClick={() => actions.onEdit(row)}
                    />
                    <IconButton
                      id={`price-history-delete-${row.date}`}
                      icon={<Trash2 size={14} />}
                      size="sm"
                      variant="error"
                      aria-label={t("price_history.action_delete")}
                      onClick={() => actions.onDelete(row)}
                      disabled={actions.deletingDate === row.date}
                    />
                  </div>
                </td>
              )}
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
