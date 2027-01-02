import { useTranslation } from "react-i18next";
import { selectHasExternalProvider, useAppStore } from "@/lib/store";
import { FoldButton } from "@/ui/components/button/FoldButton";
import { FIGURE_HEADER, PINNED_ACTIONS_HEADER, PINNED_ASSET_HEADER } from "../shared/pinnedColumns";
import { ClosedHoldingRow } from "./ClosedHoldingRow";
import type { useAccountDetailsView } from "./useAccountDetailsView";
import { useClosedSection } from "./useClosedSection";
import type { PinnedScrollbarState } from "./usePinnedScrollbar";

interface ClosedPositionsProps {
  accountId: string;
  view: ReturnType<typeof useAccountDetailsView>;
  scrollbar: PinnedScrollbarState;
}

/**
 * ACD-048 — the closed positions, folded or not.
 * TODO-022 — as wide as the window so it stays put while the active table scrolls; when its own
 * columns need more, it scrolls with the rest.
 */
export function ClosedPositions({ accountId, view, scrollbar }: ClosedPositionsProps) {
  const { t } = useTranslation();
  // MKT-212 — without an External provider nothing here may start a fetch.
  const hasExternalProvider = useAppStore(selectHasExternalProvider);
  const { closedSectionOpen, toggleClosedSection } = useClosedSection(accountId);
  return (
    <div
      id="closed-holdings-section"
      className={`mt-2 min-w-max ${scrollbar.closedStaysPut ? "sticky left-0" : ""} ${
        scrollbar.viewportWidth === 0 ? "w-full" : ""
      }`}
      style={scrollbar.viewportWidth === 0 ? undefined : { width: scrollbar.viewportWidth }}
    >
      <FoldButton
        id="account-closed-positions-toggle"
        title={t("account_details.closed_positions_header")}
        isOpen={closedSectionOpen}
        onToggle={toggleClosedSection}
      />
      {closedSectionOpen && (
        <table className="w-full border-collapse">
          <thead className="sticky top-0 bg-m3-surface-container z-20">
            <tr>
              <th className={PINNED_ACTIONS_HEADER}>{t("transaction.column_actions")}</th>
              {/* TODO-021 — as wide as its content, like the rows' Asset cell */}
              <th className={`${PINNED_ASSET_HEADER} w-px whitespace-nowrap`}>
                {t("account_details.column_asset")}
              </th>
              {/* ACD-049 — P&L and last sold date */}
              <th className={FIGURE_HEADER}>{t("account_details.column_realized_pnl")}</th>
              {/* DIV-073 — dividends received + total revenues */}
              <th className={FIGURE_HEADER}>{t("account_details.column_dividends_received")}</th>
              <th className={FIGURE_HEADER}>{t("account_details.column_total_revenues")}</th>
              <th className={FIGURE_HEADER}>{t("account_details.column_closed_on")}</th>
            </tr>
          </thead>
          <tbody>
            {view.closedHoldings.map((row) => (
              <ClosedHoldingRow
                key={row.assetId}
                row={row}
                accountId={accountId}
                onBackfillPriceHistory={
                  view.readOnly || !hasExternalProvider
                    ? undefined
                    : view.handleBackfillPriceHistory
                }
                isBackfillingPriceHistory={view.backfillingAssetIds.includes(row.assetId)}
              />
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}
