import { useNavigate } from "@tanstack/react-router";
import { AlertTriangle, Hand } from "lucide-react";
import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { patchModalSearch } from "@/lib/modalSearch";
import { LinkButton } from "@/ui/components/button/LinkButton";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";

type HoldingPriceCellProps = {
  row: HoldingRowViewModel;
  /** MKT-158 — the asset's price is typed by hand (`price_refresh_blocked`). */
  isPriceRefreshBlocked: boolean;
  /** Nothing is recorded here (an archived account, the demo): the edit-missing-ticker shortcut is hidden. */
  readOnly: boolean;
};

/** MKT-030 — Current price; MKT-032 diagnostic states; MKT-140 staleness; MKT-142 source badge */
export function HoldingPriceCell({ row, isPriceRefreshBlocked, readOnly }: HoldingPriceCellProps) {
  const { t } = useTranslation();
  const navigate = useNavigate();

  const handleEditMissingTicker = useCallback(() => {
    patchModalSearch(navigate, {
      modal: "edit-asset",
      editAssetId: row.assetId,
      focusField: "reference",
    });
  }, [navigate, row.assetId]);

  return (
    <td id={`holding-current-price-${row.assetId}`} className="m3-td text-right tabular-nums">
      <div className="flex flex-col items-end gap-0.5">
        {row.currentPrice.kind === "present" ? (
          <>
            <span>{row.currentPrice.formatted}</span>
            <div className="flex items-center gap-1.5">
              {row.sourceLabel && (
                <span className="text-[10px] uppercase tracking-wide px-1.5 py-0.5 rounded bg-m3-surface-container-highest text-m3-on-surface-variant">
                  {t(row.sourceLabel)}
                </span>
              )}
              {/* MKT-207 — an outdated price says so in place of its quiet age */}
              {row.staleness &&
                (row.priceOutdated ? (
                  <span
                    id={`holding-price-outdated-${row.assetId}`}
                    className="flex items-center gap-1 whitespace-nowrap text-[10px] font-medium text-m3-warning"
                  >
                    <AlertTriangle size={11} aria-hidden="true" />
                    {t("mkt.outdated.row_label", {
                      age: t(row.staleness.key, row.staleness.params),
                    })}
                  </span>
                ) : (
                  <span className="text-[10px] text-m3-on-surface-variant">
                    {t(row.staleness.key, row.staleness.params)}
                  </span>
                ))}
            </div>
          </>
        ) : row.currentPrice.kind === "missing_ticker" ? (
          /* Where nothing is recorded: the edit-missing-ticker shortcut (a write)
           is hidden; the plain state text shows instead. */
          !readOnly ? (
            <LinkButton
              id={`action-edit-missing-ticker-${row.assetId}`}
              onClick={handleEditMissingTicker}
              className="text-sm"
            >
              {t("mkt.price_state.missing_ticker")}
            </LinkButton>
          ) : (
            <span className="text-m3-on-surface-variant text-sm">
              {t("mkt.price_state.missing_ticker")}
            </span>
          )
        ) : (
          <span className="text-m3-on-surface-variant text-sm">
            {t("mkt.price_state.no_price_available")}
          </span>
        )}
        {/* MKT-222 — why this computer's last fetch did not update the price */}
        {row.fetchFailure && (
          <span
            id={`holding-price-fetch-failure-${row.assetId}`}
            title={
              row.fetchFailedOn
                ? t("mkt.fetch_failure.tooltip", { date: row.fetchFailedOn })
                : undefined
            }
            className="max-w-56 text-right text-[10px] text-m3-warning"
          >
            {t(row.fetchFailure.key)}
          </span>
        )}
        {/* MKT-158 — a price typed by hand says so, under the price or under the
          diagnostic of a missing one */}
        {isPriceRefreshBlocked && (
          <span
            id={`holding-price-typed-by-hand-${row.assetId}`}
            className="flex items-center gap-1 text-[10px] text-m3-on-surface-variant"
          >
            <Hand size={11} aria-hidden="true" />
            {t("mkt.typed_by_hand.row_label")}
          </span>
        )}
      </div>
    </td>
  );
}
