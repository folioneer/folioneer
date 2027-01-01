import type { TFunction } from "i18next";
import { Info } from "lucide-react";
import { useTranslation } from "react-i18next";
import { AtCostMark } from "../shared/AtCostMark";
import type { PeriodRowViewModel } from "../shared/presenter";

interface AccountPerformanceTableProps {
  rows: PeriodRowViewModel[];
  showYtd: boolean;
  showAnnualized: boolean;
  /** Base of every id/data-testid, so two pages rendering this table never emit colliding ids. */
  idPrefix?: string;
  /**
   * PRF-083 — in an asset-scoped read, why a period-over-period or year-to-date cell has no
   * figure (the position was not held at the window's start), shown as the dash's tooltip.
   */
  absentWindowHint?: string;
}

/** A row's period: its month, its year, or its year to date (PRF-044). */
function periodText(row: PeriodRowViewModel, t: TFunction): string {
  if (row.month !== null) return t(row.periodLabel);
  if (row.isCurrentYear) return t("account_performance.period_current_year", { year: row.year });
  return row.periodLabel;
}

/** PRF-088 — a lifetime percentage absent for the cause the note names: "—" with an info mark. */
function SuppressedPct({ label }: { label: string }) {
  return (
    <span className="inline-flex items-center gap-1 text-m3-on-surface-variant" title={label}>
      —<Info size={14} aria-hidden="true" />
    </span>
  );
}

export function AccountPerformanceTable({
  rows,
  showYtd,
  showAnnualized,
  idPrefix = "account-performance",
  absentWindowHint,
}: AccountPerformanceTableProps) {
  const { t } = useTranslation();

  return (
    <div className="m3-table-container">
      <table
        id={`${idPrefix}-table`}
        data-testid={`${idPrefix}-table`}
        className="w-full border-collapse"
      >
        <thead className="sticky top-0 bg-m3-surface-container z-10">
          {/* Each performance metric spans a Value + % pair (grouped header). */}
          <tr>
            <th scope="col" rowSpan={2} className="m3-th align-bottom">
              {t("account_performance.column_period")}
            </th>
            {/* PRF-070-074 — Global Value bridge, read left-to-right as a sum:
                Prev + Cash + Asset + Dividends + P&L = End Value. */}
            <th scope="col" rowSpan={2} className="m3-th text-right align-bottom">
              {t("account_performance.column_prev_value")}
            </th>
            <th scope="col" rowSpan={2} className="m3-th text-right align-bottom">
              {t("account_performance.column_flows")}
            </th>
            <th scope="col" rowSpan={2} className="m3-th text-right align-bottom">
              {t("account_performance.column_dividends")}
            </th>
            <th scope="col" rowSpan={2} className="m3-th text-right align-bottom">
              {t("account_performance.column_pnl")}
            </th>
            <th scope="col" rowSpan={2} className="m3-th text-right align-bottom">
              {t("account_performance.column_end_value")}
            </th>
            <th scope="colgroup" colSpan={2} className="m3-th text-center">
              {t("account_performance.column_period_over_period")}
            </th>
            {/* PRF-037 — YTD column present only in month view */}
            {showYtd && (
              <th
                id={`${idPrefix}-col-ytd`}
                data-testid={`${idPrefix}-col-ytd`}
                scope="colgroup"
                colSpan={2}
                className="m3-th text-center"
              >
                {t("account_performance.column_year_to_date")}
              </th>
            )}
            <th scope="colgroup" colSpan={2} className="m3-th text-center">
              {t("account_performance.column_since_inception")}
            </th>
            {/* Year-view only: annualized cumulative since-inception return (CAGR). */}
            {showAnnualized && (
              <th
                id={`${idPrefix}-col-annualized`}
                data-testid={`${idPrefix}-col-annualized`}
                scope="col"
                rowSpan={2}
                className="m3-th text-right align-bottom"
                title={t("account_performance.column_annualized_yield_tooltip")}
              >
                {t("account_performance.column_annualized_yield")}
              </th>
            )}
          </tr>
          <tr>
            <th scope="col" id={`${idPrefix}-subcol-pop-value`} className="m3-th text-right">
              {t("account_performance.subcol_value")}
            </th>
            <th scope="col" id={`${idPrefix}-subcol-pop-pct`} className="m3-th text-right">
              {t("account_performance.subcol_pct")}
            </th>
            {showYtd && (
              <>
                <th scope="col" id={`${idPrefix}-subcol-ytd-value`} className="m3-th text-right">
                  {t("account_performance.subcol_value")}
                </th>
                <th scope="col" id={`${idPrefix}-subcol-ytd-pct`} className="m3-th text-right">
                  {t("account_performance.subcol_pct")}
                </th>
              </>
            )}
            <th scope="col" id={`${idPrefix}-subcol-since-value`} className="m3-th text-right">
              {t("account_performance.subcol_value")}
            </th>
            <th scope="col" id={`${idPrefix}-subcol-since-pct`} className="m3-th text-right">
              {t("account_performance.subcol_pct")}
            </th>
          </tr>
        </thead>
        <tbody>
          {/* PRF-041 — rows rendered in backend order (most-recent first) */}
          {rows.map((row) => (
            <tr
              key={row.rowKey}
              id={`${idPrefix}-row-${row.rowKey}`}
              data-testid={`${idPrefix}-row-${row.rowKey}`}
            >
              <td className="m3-td">{periodText(row, t)}</td>
              <td data-testid={`${idPrefix}-prev-value-${row.rowKey}`} className="m3-td text-right">
                {row.previousValueFormatted}
              </td>
              <td
                data-testid={`${idPrefix}-flow-${row.rowKey}`}
                className={`m3-td text-right ${row.externalFlow.colorClass}`}
              >
                {row.externalFlow.formatted}
              </td>
              <td data-testid={`${idPrefix}-dividends-${row.rowKey}`} className="m3-td text-right">
                {row.dividendsFormatted}
              </td>
              <td
                data-testid={`${idPrefix}-pnl-${row.rowKey}`}
                className={`m3-td text-right ${row.pnl.colorClass}`}
              >
                {row.pnl.formatted}
              </td>
              <td className="m3-td text-right font-medium">
                <span className="inline-flex items-center gap-1">
                  <AtCostMark id={`${idPrefix}-at-cost-${row.rowKey}`} names={row.atCost} />
                  {row.endValueFormatted}
                </span>
              </td>
              <td
                data-testid={`${idPrefix}-pop-value-${row.rowKey}`}
                className={`m3-td text-right ${row.periodOverPeriod.colorClass}`}
                title={row.periodOverPeriod.absent ? absentWindowHint : undefined}
              >
                {row.periodOverPeriod.gainFormatted}
              </td>
              <td
                data-testid={`${idPrefix}-pop-pct-${row.rowKey}`}
                className={`m3-td text-right ${row.periodOverPeriod.colorClass}`}
                title={row.periodOverPeriod.absent ? absentWindowHint : undefined}
              >
                {row.periodOverPeriod.pctFormatted}
              </td>
              {showYtd && (
                <>
                  <td
                    data-testid={`${idPrefix}-ytd-value-${row.rowKey}`}
                    className={`m3-td text-right ${row.yearToDate?.colorClass ?? ""}`}
                    title={row.yearToDate?.absent ? absentWindowHint : undefined}
                  >
                    {row.yearToDate?.gainFormatted ?? "—"}
                  </td>
                  <td
                    data-testid={`${idPrefix}-ytd-pct-${row.rowKey}`}
                    className={`m3-td text-right ${row.yearToDate?.colorClass ?? ""}`}
                    title={row.yearToDate?.absent ? absentWindowHint : undefined}
                  >
                    {row.yearToDate?.pctFormatted ?? "—"}
                  </td>
                </>
              )}
              <td
                data-testid={`${idPrefix}-since-value-${row.rowKey}`}
                className={`m3-td text-right ${row.sinceInception.colorClass}`}
              >
                {row.sinceInception.gainFormatted}
              </td>
              <td
                data-testid={`${idPrefix}-since-pct-${row.rowKey}`}
                className={`m3-td text-right ${row.sinceInception.colorClass}`}
              >
                {row.sinceInceptionExplained ? (
                  <SuppressedPct label={t("account_performance.lifetime_unavailable_mark")} />
                ) : (
                  row.sinceInception.pctFormatted
                )}
              </td>
              {showAnnualized && (
                <td
                  data-testid={`${idPrefix}-annualized-${row.rowKey}`}
                  className={`m3-td text-right ${row.annualizedYield?.colorClass ?? ""}`}
                >
                  {row.sinceInceptionExplained ? (
                    <SuppressedPct label={t("account_performance.lifetime_unavailable_mark")} />
                  ) : (
                    (row.annualizedYield?.pctFormatted ?? "—")
                  )}
                </td>
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
