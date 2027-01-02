import { useNavigate } from "@tanstack/react-router";
import { AlertTriangle, Hand } from "lucide-react";
import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { patchModalSearch } from "@/lib/modalSearch";
import { LinkButton } from "@/ui/components/button/LinkButton";
import { WarningChip } from "@/ui/components/chip/WarningChip";
import { HoverDetail } from "@/ui/components/hover/HoverDetail";
import { FigureCurrency } from "@/ui/components/quantity/FigureCurrency";
import { formatIsoDayMonth } from "@/ui/format/date";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import { FIGURE_CELL } from "../shared/pinnedColumns";

type HoldingPriceCellProps = {
  row: HoldingRowViewModel;
  /** The asset's currency where it is not the account's, null otherwise. */
  foreignCurrency: string | null;
  /** MKT-158 — the asset's price is typed by hand (`price_refresh_blocked`). */
  isPriceRefreshBlocked: boolean;
  /** Nothing is recorded here (an archived account, the demo): the edit-missing-ticker shortcut is hidden. */
  readOnly: boolean;
};

/**
 * MKT-030 — the current price on one line, or why there is none (MKT-032). Its source and its
 * age are read on hover (MKT-140, MKT-142); what to watch comes before it.
 */
export function HoldingPriceCell({
  row,
  foreignCurrency,
  isPriceRefreshBlocked,
  readOnly,
}: HoldingPriceCellProps) {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();

  const handleEditMissingTicker = useCallback(() => {
    patchModalSearch(navigate, {
      modal: "edit-asset",
      editAssetId: row.assetId,
      focusField: "reference",
    });
  }, [navigate, row.assetId]);

  const isOutdated =
    row.currentPrice.kind === "present" && row.priceOutdated && row.staleness !== null;
  const failureHint =
    row.fetchFailure === null
      ? undefined
      : t(row.fetchFailure.key, {
          date: formatIsoDayMonth(row.fetchFailure.failedOn, i18n.language),
        });

  const source = row.sourceLabel ? t(row.sourceLabel) : "";
  const age = row.staleness ? t(row.staleness.key, row.staleness.params) : "";
  const sourceAndAge = source && age ? `${source} · ${age}` : source || age;

  return (
    <td id={`holding-current-price-${row.assetId}`} className={FIGURE_CELL}>
      <div className="flex items-center justify-end gap-1.5">
        {/* MKT-207 — an outdated price says so, with its age */}
        {isOutdated && row.staleness && (
          <span title={failureHint}>
            <WarningChip
              id={`holding-price-outdated-${row.assetId}`}
              label={t("mkt.outdated.row_label", {
                age: t(row.staleness.key, row.staleness.params),
              })}
            />
            {failureHint && <span className="sr-only">{failureHint}</span>}
          </span>
        )}
        {/* MKT-222 — said by the outdated chip when there is one: one warning, never two */}
        {failureHint && !isOutdated && (
          <span
            id={`holding-price-fetch-failure-${row.assetId}`}
            role="img"
            aria-label={failureHint}
            title={failureHint}
            className="text-m3-warning"
          >
            <AlertTriangle size={14} aria-hidden="true" />
          </span>
        )}
        {/* MKT-158 — a price typed by hand says so, even with no price at all */}
        {isPriceRefreshBlocked && (
          <span
            id={`holding-price-typed-by-hand-${row.assetId}`}
            role="img"
            aria-label={t("mkt.typed_by_hand.row_label")}
            title={t("mkt.typed_by_hand.row_label")}
          >
            <Hand size={14} aria-hidden="true" />
          </span>
        )}
        {row.currentPrice.kind === "present" ? (
          <HoverDetail id={`holding-price-source-${row.assetId}`} detail={sourceAndAge}>
            <span>
              {row.currentPrice.formatted}
              <FigureCurrency currency={foreignCurrency} />
            </span>
          </HoverDetail>
        ) : row.currentPrice.kind === "missing_ticker" && !readOnly ? (
          <LinkButton
            id={`action-edit-missing-ticker-${row.assetId}`}
            onClick={handleEditMissingTicker}
            className="text-sm"
          >
            {t("mkt.price_state.missing_ticker")}
          </LinkButton>
        ) : (
          /* Where nothing is recorded, the edit-missing-ticker shortcut is plain text. */
          <span>
            {row.currentPrice.kind === "missing_ticker"
              ? t("mkt.price_state.missing_ticker")
              : t("mkt.price_state.no_price_available")}
          </span>
        )}
      </div>
    </td>
  );
}
