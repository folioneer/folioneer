import { useNavigate } from "@tanstack/react-router";
import {
  Coins,
  FileUp,
  Gift,
  Percent,
  PlusCircle,
  RefreshCw,
  RotateCcw,
  ScrollText,
  Sprout,
  TrendingUp,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { PERF_PERIODS, type StoredPerfPeriod } from "@/lib/perfPeriodStorage";
import { selectDemoOpen, selectHasExternalProvider, useAppStore } from "@/lib/store";
import { Button } from "@/ui/components/button/Button";
import { IconButton } from "@/ui/components/button/IconButton";
import { WarningChip } from "@/ui/components/chip/WarningChip";
import { CompactSelect } from "@/ui/components/field/CompactSelect";
import { DateField } from "@/ui/components/field/DateField";
import { formatIsoDateTime } from "@/ui/format/date";
import { useUnarchiveAccount } from "../archiving/useUnarchiveAccount";
import { useRefreshAccountPrices } from "../refresh_prices/useRefreshAccountPrices";
import type { useAccountDetailsView } from "./useAccountDetailsView";

interface AccountDetailsHeaderProps {
  accountId: string;
  view: ReturnType<typeof useAccountDetailsView>;
}

/** The account page's header: its date, its total and its actions, and what it is read as. */
export function AccountDetailsHeader({ accountId, view }: AccountDetailsHeaderProps) {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  // MKT-212 — without an External provider nothing here may start a fetch.
  const hasExternalProvider = useAppStore(selectHasExternalProvider);
  // DEM-020 — the demo offers no action that would write.
  const demoOpen = useAppStore(selectDemoOpen);
  const { unarchive, isUnarchiving } = useUnarchiveAccount(accountId);
  const { isPending: isRefreshPending, refresh: refreshPrices } =
    useRefreshAccountPrices(accountId);
  return (
    <>
      {/* Summary header */}
      <div className="px-6 py-4 bg-m3-surface-container-high">
        {view.isLoading ? (
          <div className="h-4 w-32 bg-m3-surface-variant rounded animate-pulse" />
        ) : view.summary ? (
          <div className="flex items-center justify-between gap-4 flex-wrap">
            {/* flex-wrap — the stats + action buttons can overflow the window width
                  on narrow viewports/fonts; wrapping keeps every button clickable
                  instead of letting nowrap stats overlap them. */}
            <div className="flex items-center gap-4 min-w-0 flex-wrap">
              {/* Read-only "holdings as of a past date" selector. Leads the
                    header, label-less (named via aria-label, F24). Picking a past
                    date switches the page into the read-only as-of view; clearing
                    it (or picking today) returns to the live view. */}
              <div className="w-44 shrink-0">
                <DateField
                  id="account-details-as-of-date"
                  aria-label={t("account_details.as_of_date_label")}
                  title={t("account_details.as_of_date_label")}
                  placeholder={t("account_details.as_of_today_placeholder")}
                  value={view.asOfDisplayDate}
                  onChange={(e) => view.setAsOfDate(e.target.value)}
                />
              </div>
              {/* ACD-054 — performance-column period selector. The windowed
                    returns are a live-view metric, so the selector is hidden in
                    the read-only as-of view (the column pins to since-start). */}
              {!view.isAsOf && (
                <div className="w-40 shrink-0">
                  <CompactSelect<StoredPerfPeriod>
                    id="account-details-perf-period"
                    label={t("account_details.perf_period_label")}
                    value={view.perfPeriod}
                    options={PERF_PERIODS.map((period) => ({
                      value: period,
                      label: t(`account_details.perf_period_${period}`),
                    }))}
                    onChange={view.setPerfPeriod}
                  />
                </div>
              )}
              {/* CSH-094 / #864 — Global Value (cash + priced holdings, account currency), the
                    header's only total (the validated mock) */}
              <p className="text-sm text-m3-on-surface-variant whitespace-nowrap">
                {t("account_details.total_global_value")}:{" "}
                <span className="font-semibold text-m3-on-surface">
                  {view.summary.totalGlobalValue}
                </span>
              </p>
              {/* MKT-208 — the account counts its outdated prices; nothing at zero */}
              {view.summary.outdatedPriceCount > 0 && (
                <WarningChip
                  id="account-details-outdated-price-count"
                  label={t("mkt.outdated.count", { count: view.summary.outdatedPriceCount })}
                />
              )}
            </div>
            {/* ACD-036 — header actions: big square icon buttons, name shown as tooltip */}
            <div className="flex items-center gap-2 flex-wrap">
              {/* PRF-010 — per-account "Performance" entry point (navigates via router path) */}
              <IconButton
                id="account-details-performance"
                shape="square"
                size="lg"
                variant="tonal"
                icon={<TrendingUp size={20} />}
                onClick={() =>
                  void navigate({
                    to: "/accounts/$accountId/performance",
                    params: { accountId },
                  })
                }
                aria-label={t("account_details.action_performance")}
                title={t("account_details.action_performance")}
              />
              {/* TRX-036 — per-account overall transaction journal */}
              <IconButton
                id="account-details-journal"
                shape="square"
                size="lg"
                variant="tonal"
                icon={<ScrollText size={20} />}
                onClick={() =>
                  void navigate({
                    to: "/accounts/$accountId/journal",
                    params: { accountId },
                  })
                }
                aria-label={t("account_details.action_journal")}
                title={t("account_details.action_journal")}
              />
              {/* MKT-131 — per-account "Refresh prices"; hidden in read-only as-of and
                    in a computer with no External provider chosen (MKT-212) */}
              {!view.readOnly && hasExternalProvider && (
                <IconButton
                  id="account-details-refresh-prices"
                  shape="square"
                  size="lg"
                  variant="tonal"
                  icon={<RefreshCw size={20} className={isRefreshPending ? "animate-spin" : ""} />}
                  disabled={isRefreshPending}
                  onClick={() => void refreshPrices()}
                  aria-label={t("account_details.action_refresh_prices")}
                  title={t("account_details.action_refresh_prices")}
                />
              )}
              {/* #864's mock — Record actions, big square buttons. Cash Deposit/Withdraw
                    are NOT here — they live on the always-present cash row (CSH-019).
                    Hidden in read-only as-of (#864's mock). */}
              {!view.readOnly && (
                <>
                  {/* #864's mock — Open balance ("Add a position") */}
                  <IconButton
                    id="add-menu-open-balance"
                    shape="square"
                    size="lg"
                    variant="tonal"
                    icon={<PlusCircle size={20} />}
                    onClick={view.handleOpenBalanceOpen}
                    aria-label={t("account_details.action_open_balance")}
                    title={t("account_details.action_open_balance")}
                  />
                  {/* IMP — Import a file into this account */}
                  <IconButton
                    id="add-menu-import"
                    shape="square"
                    size="lg"
                    variant="tonal"
                    icon={<FileUp size={20} />}
                    onClick={view.handleImportOpen}
                    aria-label={t("account_details.action_import")}
                    title={t("account_details.action_import")}
                  />
                  {/* #864's mock — Record dividend */}
                  <IconButton
                    id="add-menu-dividend"
                    shape="square"
                    size="lg"
                    variant="tonal"
                    icon={<Coins size={20} />}
                    onClick={view.handleDividendOpen}
                    aria-label={t("account_details.action_record_dividend")}
                    title={t("account_details.action_record_dividend")}
                  />
                  {/* #864's mock — Record free shares */}
                  <IconButton
                    id="add-menu-free-shares"
                    shape="square"
                    size="lg"
                    variant="tonal"
                    icon={<Gift size={20} />}
                    onClick={view.handleFreeSharesOpen}
                    aria-label={t("account_details.action_record_free_shares")}
                    title={t("account_details.action_record_free_shares")}
                  />
                  {/* #864's mock — Record one-off management fee; hidden when the
                        account has the mechanism disabled (FEE-076) */}
                  {view.managementFeesEnabled && (
                    <IconButton
                      id="add-menu-management-fee"
                      shape="square"
                      size="lg"
                      variant="tonal"
                      icon={<Percent size={20} />}
                      onClick={view.handleManagementFeeOpen}
                      aria-label={t("account_details.action_record_management_fee")}
                      title={t("account_details.action_record_management_fee")}
                    />
                  )}
                  {/* #864's mock — Record interest; NOT gated by the management-fees
                        account parameter (INT-050) */}
                  <IconButton
                    id="add-menu-interest"
                    shape="square"
                    size="lg"
                    variant="tonal"
                    icon={<Sprout size={20} />}
                    onClick={view.handleInterestOpen}
                    aria-label={t("account_details.action_record_interest")}
                    title={t("account_details.action_record_interest")}
                  />
                </>
              )}
            </div>
            {/* AGT-069 — which AI agent created the account, and in which session */}
            {view.summary.createdBy && (
              <p
                id="account-details-created-by"
                className="basis-full text-xs text-m3-on-surface-variant"
              >
                {t("account_details.created_by_agent", {
                  agent: view.summary.createdBy.agent,
                  when: formatIsoDateTime(view.summary.createdBy.session_started_at, i18n.language),
                })}
              </p>
            )}
          </div>
        ) : null}
      </div>

      {/* ACC-061 / ACC-063 — an archived account is read, and unarchived from here */}
      {view.archived && (
        <div
          id="account-details-archived-banner"
          className="flex items-center justify-between gap-3 px-6 py-2 bg-m3-tertiary-container text-m3-on-tertiary-container text-sm"
        >
          <span>{t("account_details.archived_banner")}</span>
          {!demoOpen && (
            <Button
              id="account-details-unarchive"
              variant="secondary"
              size="sm"
              icon={<RotateCcw size={14} />}
              disabled={isUnarchiving}
              onClick={() => void unarchive()}
            >
              {t("account.action_unarchive")}
            </Button>
          )}
        </div>
      )}

      {/* Read-only as-of banner: shown while a past date is selected. */}
      {view.isAsOf && (
        <div
          id="account-details-as-of-banner"
          className="flex items-center justify-between gap-3 px-6 py-2 bg-m3-tertiary-container text-m3-on-tertiary-container text-sm"
        >
          <span>{t("account_details.as_of_banner", { date: view.asOfDateFormatted })}</span>
          <Button
            id="account-details-as-of-reset"
            variant="secondary"
            size="sm"
            icon={<RotateCcw size={14} />}
            onClick={() => view.setAsOfDate("")}
          >
            {t("account_details.as_of_back_to_today")}
          </Button>
        </div>
      )}
    </>
  );
}
