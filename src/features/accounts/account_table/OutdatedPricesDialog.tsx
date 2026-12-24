import { ChevronRight } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/ui/components/button/Button";
import { IconButton } from "@/ui/components/button/IconButton";
import { Dialog } from "@/ui/components/modal/Dialog";
import type { OutdatedPriceRow } from "../shared/outdatedPrices";

interface OutdatedPricesDialogProps {
  isOpen: boolean;
  rows: OutdatedPriceRow[];
  onClose: () => void;
  /** Opens the account of a line, on its holding. */
  onHoldingOpen: (accountId: string, assetId: string) => void;
}

/** MKT-209 — which prices are outdated, and in which account. */
export function OutdatedPricesDialog({
  isOpen,
  rows,
  onClose,
  onHoldingOpen,
}: OutdatedPricesDialogProps) {
  const { t } = useTranslation();
  return (
    <Dialog
      id="outdated-prices-dialog"
      isOpen={isOpen}
      onClose={onClose}
      title={t("mkt.outdated.title")}
      maxWidth="max-w-2xl"
      actions={
        <Button id="outdated-prices-dismiss" variant="tonal" onClick={onClose}>
          {t("action.close")}
        </Button>
      }
    >
      <div className="overflow-x-auto">
        <table className="w-full text-sm">
          <thead>
            <tr className="border-b border-m3-surface-variant text-xs text-m3-on-surface-variant">
              <th scope="col" className="py-2 text-left font-medium">
                {t("mkt.outdated.column_account")}
              </th>
              <th scope="col" className="py-2 pl-4 text-left font-medium">
                {t("mkt.outdated.column_asset")}
              </th>
              <th scope="col" className="py-2 pl-4 text-right font-medium">
                {t("mkt.outdated.column_value")}
              </th>
              <th scope="col" className="py-2 pl-4 text-right font-medium">
                {t("mkt.outdated.column_last_price")}
              </th>
              <th scope="col" className="w-8">
                <span className="sr-only">{t("account.column_actions")}</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr
                key={`${row.accountId}-${row.assetId}`}
                id={`outdated-price-${row.accountId}-${row.assetId}`}
                onClick={() => onHoldingOpen(row.accountId, row.assetId)}
                className="cursor-pointer border-b border-m3-surface-variant/40 transition-colors hover:bg-m3-on-surface/6"
              >
                <td className="py-2.5 pl-1 text-left">{row.accountName}</td>
                <td className="py-2.5 pl-4 text-left font-medium text-m3-on-surface">
                  {row.assetName}
                </td>
                <td className="whitespace-nowrap py-2.5 pl-4 text-right tabular-nums text-m3-on-surface">
                  {row.value}
                </td>
                <td className="whitespace-nowrap py-2.5 pl-4 text-right tabular-nums text-m3-on-surface">
                  {row.priceDate}
                  {row.age && (
                    <span className="text-xs text-m3-on-surface-variant">
                      {` · ${t(row.age.key, row.age.params)}`}
                    </span>
                  )}
                </td>
                <td className="py-1">
                  {/* F29 — the line's own control; a click elsewhere on the line does the same */}
                  <IconButton
                    id={`outdated-price-open-${row.accountId}-${row.assetId}`}
                    size="sm"
                    icon={<ChevronRight size={16} aria-hidden="true" />}
                    aria-label={t("mkt.outdated.open_holding", {
                      asset: row.assetName,
                      account: row.accountName,
                    })}
                    onClick={(e) => {
                      e.stopPropagation();
                      onHoldingOpen(row.accountId, row.assetId);
                    }}
                  />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </Dialog>
  );
}
