import { useTranslation } from "react-i18next";
import type { PortfolioTotal } from "@/bindings";
import { microToFormatted } from "@/lib/microUnits";
import { WarningChipButton } from "@/ui/components/chip/WarningChipButton";
import { formatAccountRowTotalUnrealizedPnl } from "../shared/presenter";
import { ACCOUNT_CELL } from "./rowStyles";

interface PortfolioTotalRowProps {
  total: PortfolioTotal;
  /** DEM-020 — the list has no actions column. */
  readOnly: boolean;
  /** Opens the list of the outdated prices the chip counts (MKT-209). */
  onOpenOutdated: () => void;
}

/** ACC-030/031 — the portfolio total closes the list, outside the sortable rows. */
export function PortfolioTotalRow({ total, readOnly, onOpenOutdated }: PortfolioTotalRowProps) {
  const { t } = useTranslation();
  return (
    <tfoot>
      <tr
        id="account-portfolio-total"
        className="h-10 border-t-2 border-m3-outline/20 bg-m3-surface-container"
      >
        <td className={ACCOUNT_CELL} colSpan={readOnly ? 4 : 5}>
          <span className="font-semibold text-m3-on-surface">{t("account.total")}</span>
          {/* ACC-028 / ACC-027F — an account left out, or a cost with no rate on its date */}
          {total.incomplete && (
            <span
              id="account-portfolio-total-incomplete"
              className="ml-2 text-xs text-m3-on-surface-variant"
            >
              {t("account.total_incomplete")}
            </span>
          )}
          {/* MKT-206 — the portfolio counts its outdated prices; nothing at zero */}
          {total.outdated_price_count > 0 && (
            <span className="ml-3 inline-flex align-middle">
              <WarningChipButton
                id="account-portfolio-total-outdated"
                label={t("mkt.outdated.count", { count: total.outdated_price_count })}
                onOpen={onOpenOutdated}
              />
            </span>
          )}
        </td>
        <td
          id="account-portfolio-total-value"
          className={`${ACCOUNT_CELL} text-right tabular-nums`}
        >
          <span className="font-semibold text-m3-on-surface">
            {microToFormatted(total.total_global_value, 2)}
          </span>
          <span className="ml-1 text-xs text-m3-on-surface-variant">{total.currency}</span>
        </td>
        <td
          id="account-portfolio-total-unrealized-pnl"
          className={`${ACCOUNT_CELL} text-right tabular-nums`}
        >
          <span
            className={`font-semibold ${
              total.total_unrealized_pnl == null || total.total_unrealized_pnl === 0
                ? "text-m3-on-surface-variant"
                : total.total_unrealized_pnl < 0
                  ? "text-m3-loss"
                  : "text-m3-gain"
            }`}
          >
            {formatAccountRowTotalUnrealizedPnl(total.total_unrealized_pnl)}
          </span>
        </td>
        <td className={ACCOUNT_CELL} />
      </tr>
    </tfoot>
  );
}
