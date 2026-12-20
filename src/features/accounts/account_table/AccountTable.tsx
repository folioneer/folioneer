import { X } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { microToFormatted } from "@/lib/microUnits";
import { Button } from "@/ui/components/button/Button";
import { IconButton } from "@/ui/components/button/IconButton";
import { WarningChip } from "@/ui/components/chip/WarningChip";
import { ConfirmationDialog } from "@/ui/components/modal/Dialog";
import { SortIcon } from "@/ui/components/SortIcon";
import { EditAccountModal } from "../edit_account_modal/EditAccountModal";
import { formatAccountRowTotalUnrealizedPnl, wrapperLabel } from "../shared/presenter";
import { useAccountSummaries } from "../useAccountSummaries";
import { useAccounts } from "../useAccounts";
import { useWrapperLists } from "../useWrapperLists";
import { AccountRow } from "./AccountRow";
import { useAccountArchiving } from "./useAccountArchiving";
import { useAccountTable } from "./useAccountTable";

interface AccountTableProps {
  searchTerm: string;
  /** Whether the archived accounts are listed. */
  showArchived: boolean;
  /** ACD-010 — callback when the user clicks an account row (excluding action buttons). */
  onAccountClick: (accountId: string) => void;
}

export function AccountTable({ searchTerm, showArchived, onAccountClick }: AccountTableProps) {
  const { t, i18n } = useTranslation();
  // ACC-046 — the wrapper lists name each account's wrapper.
  const wrapperLists = useWrapperLists();
  // ACC-051 (#769, the validated mock) — the holder whose accounts are shown; none for all.
  const [holder, setHolder] = useState<string | null>(null);
  const labelOf = (wrapperId: string | null) =>
    wrapperLabel(wrapperLists, wrapperId, i18n.language);
  // ACC-021 — list-page data comes from get_account_summaries (enriched with
  // total_global_value); mutations (delete + delete-summary) remain on the bare
  // useAccounts hook since they don't need the per-account value.
  const {
    summaries,
    holders,
    portfolioTotal,
    isLoading: loading,
    error: fetchError,
    refetch,
  } = useAccountSummaries(holder);
  const { deleteAccount, getAccountDeletionSummary } = useAccounts();
  // ACC-051 — a holder no account names any more gives way to all the accounts.
  useEffect(() => {
    if (holder !== null && !holders.includes(holder)) setHolder(null);
  }, [holder, holders]);

  useEffect(() => {
    logger.info("[AccountTable] mounted");
  }, []);

  const {
    sortedAndFilteredAccounts,
    sortConfig,
    handleSort,
    handleNameKeyDown,
    handleBankNameKeyDown,
    handleGlobalValueKeyDown,
    handleUnrealizedPnlKeyDown,
    handleYtdPctKeyDown,
    handleRowKeyDown,
    handleEditClick,
    handleEditClose,
    handleDeleteClick,
    handleDeleteCancel,
    isEmpty,
    isAllArchived,
    hasNoSearchResults,
    deleteData,
    deleteSummary,
    deleteDialog,
    deleteError,
    fetchingSummaryFor,
    editData,
    actionError,
    setActionError,
    handleDeleteConfirm,
    readOnly,
  } = useAccountTable(
    summaries,
    searchTerm,
    deleteAccount,
    getAccountDeletionSummary,
    onAccountClick,
    showArchived,
  );
  const archiving = useAccountArchiving(setActionError);

  const columns = readOnly ? 7 : 8;

  // ACC-032 — the portfolio total, every account's, hides while a search filters the list.
  const showPortfolioTotal =
    !loading &&
    !isEmpty &&
    !fetchError &&
    searchTerm.trim().length === 0 &&
    portfolioTotal !== null;

  return (
    <div className="m3-table-container flex-1">
      {/* ACC-019A — a failure before any dialog opens, told above the table, dismissable */}
      {actionError && (
        <div
          role="alert"
          className="mb-3 flex items-center justify-between gap-2 text-sm text-m3-error px-2"
        >
          <span>{t(actionError.key, actionError.vars)}</span>
          <IconButton
            id="account-table-dismiss-error"
            icon={<X size={14} />}
            size="sm"
            aria-label={t("action.close")}
            onClick={() => setActionError(null)}
          />
        </div>
      )}
      {/* ACC-051 (#769, the validated mock) — show one holder's accounts */}
      {(holders.length > 0 || holder !== null) && (
        <div id="account-holder-filter" className="mb-3 flex items-center gap-2 px-2">
          <span className="text-sm text-m3-on-surface-variant">{t("account.filter_holder")}</span>
          {[null, ...holders].map((name, index) => (
            <button
              key={name ?? ""}
              type="button"
              id={name === null ? "account-holder-filter-all" : `account-holder-filter-${index}`}
              aria-pressed={holder === name}
              onClick={() => setHolder(name)}
              className={`rounded-xl px-3 py-1 text-sm transition-colors ${
                holder === name
                  ? "bg-m3-primary-container text-m3-on-primary-container"
                  : "bg-m3-surface-container text-m3-on-surface hover:bg-m3-on-surface/10"
              }`}
            >
              {name ?? t("account.filter_all")}
            </button>
          ))}
        </div>
      )}
      <table className="w-full border-collapse">
        <thead className="sticky top-0 bg-m3-surface-container z-10">
          <tr>
            <th
              className="m3-th cursor-pointer"
              tabIndex={0}
              scope="col"
              aria-sort={
                sortConfig.key === "name"
                  ? sortConfig.direction === "asc"
                    ? "ascending"
                    : "descending"
                  : "none"
              }
              onClick={() => handleSort("name")}
              onKeyDown={handleNameKeyDown}
            >
              <div className="flex items-center">
                {t("account.column_name")}
                <SortIcon
                  active={sortConfig.key === "name"}
                  direction={sortConfig.key === "name" ? sortConfig.direction : null}
                />
              </div>
            </th>
            <th
              id="account-column-bank"
              className="m3-th cursor-pointer"
              tabIndex={0}
              scope="col"
              aria-sort={
                sortConfig.key === "bank_name"
                  ? sortConfig.direction === "asc"
                    ? "ascending"
                    : "descending"
                  : "none"
              }
              onClick={() => handleSort("bank_name")}
              onKeyDown={handleBankNameKeyDown}
            >
              <div className="flex items-center">
                {t("account.column_bank_name")}
                <SortIcon
                  active={sortConfig.key === "bank_name"}
                  direction={sortConfig.key === "bank_name" ? sortConfig.direction : null}
                />
              </div>
            </th>
            <th className="m3-th" scope="col">
              {t("account.column_wrapper")}
            </th>
            <th className="m3-th" scope="col">
              {t("account.column_holder")}
            </th>
            <th
              id="account-column-global-value"
              className="m3-th cursor-pointer text-right"
              tabIndex={0}
              scope="col"
              aria-sort={
                sortConfig.key === "total_global_value"
                  ? sortConfig.direction === "asc"
                    ? "ascending"
                    : "descending"
                  : "none"
              }
              onClick={() => handleSort("total_global_value")}
              onKeyDown={handleGlobalValueKeyDown}
            >
              <div className="flex items-center justify-end">
                {t("account.column_global_value")}
                <SortIcon
                  active={sortConfig.key === "total_global_value"}
                  direction={sortConfig.key === "total_global_value" ? sortConfig.direction : null}
                />
              </div>
            </th>
            <th
              id="account-column-unrealized-pnl"
              className="m3-th cursor-pointer text-right"
              tabIndex={0}
              scope="col"
              aria-sort={
                sortConfig.key === "total_unrealized_pnl"
                  ? sortConfig.direction === "asc"
                    ? "ascending"
                    : "descending"
                  : "none"
              }
              onClick={() => handleSort("total_unrealized_pnl")}
              onKeyDown={handleUnrealizedPnlKeyDown}
            >
              <div className="flex items-center justify-end">
                {t("account.column_unrealized_pnl")}
                <SortIcon
                  active={sortConfig.key === "total_unrealized_pnl"}
                  direction={
                    sortConfig.key === "total_unrealized_pnl" ? sortConfig.direction : null
                  }
                />
              </div>
            </th>
            <th
              id="account-column-ytd-pct"
              className="m3-th cursor-pointer text-right"
              tabIndex={0}
              scope="col"
              aria-sort={
                sortConfig.key === "ytd_performance_pct"
                  ? sortConfig.direction === "asc"
                    ? "ascending"
                    : "descending"
                  : "none"
              }
              onClick={() => handleSort("ytd_performance_pct")}
              onKeyDown={handleYtdPctKeyDown}
            >
              <div className="flex items-center justify-end">
                {t("account.column_ytd_performance")}
                <SortIcon
                  active={sortConfig.key === "ytd_performance_pct"}
                  direction={sortConfig.key === "ytd_performance_pct" ? sortConfig.direction : null}
                />
              </div>
            </th>
            {!readOnly && <th className="m3-th text-right">{t("account.column_actions")}</th>}
          </tr>
        </thead>
        <tbody>
          {loading ? (
            <tr>
              <td colSpan={columns} className="m3-td text-center py-12">
                <span className="text-m3-on-surface-variant animate-pulse">
                  {t("account.loading")}
                </span>
              </td>
            </tr>
          ) : fetchError ? (
            // ACC-013B — a failed read, the first one included, shows the error and its Retry
            <tr id="account-table-error">
              <td colSpan={columns} className="m3-td text-center py-12">
                <div className="flex flex-col items-center gap-3">
                  <span className="text-m3-error text-sm">{t("account.error_load")}</span>
                  <Button id="account-table-retry" variant="outline" size="sm" onClick={refetch}>
                    {t("action.retry")}
                  </Button>
                </div>
              </td>
            </tr>
          ) : isEmpty ? (
            // ACC-012 — empty state distinct from no-search-results
            <tr>
              <td
                colSpan={columns}
                className="m3-td text-center py-12 text-m3-on-surface-variant italic"
              >
                {t("account.empty")}
              </td>
            </tr>
          ) : isAllArchived ? (
            <tr id="account-table-all-archived">
              <td
                colSpan={columns}
                className="m3-td text-center py-12 text-m3-on-surface-variant italic"
              >
                {t("account.all_archived")}
              </td>
            </tr>
          ) : hasNoSearchResults ? (
            // ACC-011 — no search results (filter active, no match)
            <tr>
              <td
                colSpan={columns}
                className="m3-td text-center py-12 text-m3-on-surface-variant italic"
              >
                {t("account.no_search_results")}
              </td>
            </tr>
          ) : (
            sortedAndFilteredAccounts.map((account) => (
              <AccountRow
                key={account.id}
                account={account}
                wrapper={labelOf(account.wrapper)}
                readOnly={readOnly}
                isDeleteOpening={fetchingSummaryFor === account.id}
                onOpen={onAccountClick}
                onKeyDown={handleRowKeyDown}
                onEdit={handleEditClick}
                onDelete={handleDeleteClick}
                onArchive={archiving.ask}
                onUnarchive={archiving.unarchive}
              />
            ))
          )}
        </tbody>
        {/* ACC-030/031 — the portfolio total closes the list, outside the sortable rows */}
        {showPortfolioTotal && portfolioTotal && (
          <tfoot>
            <tr
              id="account-portfolio-total"
              className="border-t-2 border-m3-outline/20 bg-m3-surface-container"
            >
              <td className="m3-td" colSpan={4}>
                <span className="font-semibold text-m3-on-surface">{t("account.total")}</span>
                {/* ACC-028 — an unconvertible account hides a figure from the total */}
                {portfolioTotal.incomplete && (
                  <span
                    id="account-portfolio-total-incomplete"
                    className="ml-2 text-xs text-m3-on-surface-variant"
                  >
                    {t("account.total_incomplete")}
                  </span>
                )}
                {/* MKT-208 — the portfolio counts its outdated prices; nothing at zero */}
                {portfolioTotal.outdated_price_count > 0 && (
                  <span className="ml-3 inline-flex align-middle">
                    <WarningChip
                      id="account-portfolio-total-outdated"
                      label={t("mkt.outdated.count", {
                        count: portfolioTotal.outdated_price_count,
                      })}
                    />
                  </span>
                )}
              </td>
              <td id="account-portfolio-total-value" className="m3-td text-right tabular-nums">
                <span className="font-semibold text-m3-on-surface">
                  {microToFormatted(portfolioTotal.total_global_value, 2)}
                </span>
                <span className="ml-1 text-xs text-m3-on-surface-variant">
                  {portfolioTotal.currency}
                </span>
              </td>
              <td
                id="account-portfolio-total-unrealized-pnl"
                className="m3-td text-right tabular-nums"
              >
                <span
                  className={`font-semibold ${
                    portfolioTotal.total_unrealized_pnl == null ||
                    portfolioTotal.total_unrealized_pnl === 0
                      ? "text-m3-on-surface-variant"
                      : portfolioTotal.total_unrealized_pnl < 0
                        ? "text-m3-loss"
                        : "text-m3-gain"
                  }`}
                >
                  {formatAccountRowTotalUnrealizedPnl(portfolioTotal.total_unrealized_pnl)}
                </span>
              </td>
              <td className="m3-td" />
              {!readOnly && <td className="m3-td" />}
            </tr>
          </tfoot>
        )}
      </table>

      <EditAccountModal isOpen={!!editData} onClose={handleEditClose} account={editData} />

      {/* ACC-060 — archiving is confirmed; a refusal is told inside the dialog */}
      <ConfirmationDialog
        isOpen={archiving.asked !== null}
        onCancel={archiving.cancel}
        onConfirm={archiving.confirm}
        title={t("account.archive_confirm_title")}
        message={t("account.archive_confirm_message", { name: archiving.asked?.name ?? "" })}
        confirmLabel={t("account.action_archive")}
        cancelLabel={t("action.cancel")}
        variant="default"
        confirmId="confirm-archive-account"
        error={archiving.error && t(archiving.error.key, archiving.error.vars)}
      />
      {/* ACC-018 — standard confirmation dialog for an account never used */}
      <ConfirmationDialog
        isOpen={deleteDialog === "standard"}
        onCancel={handleDeleteCancel}
        onConfirm={handleDeleteConfirm}
        title={t("account.delete_confirm_title")}
        message={t("account.delete_confirm_message", {
          name: deleteData?.name ?? "",
        })}
        confirmLabel={t("action.delete")}
        cancelLabel={t("action.cancel")}
        variant="danger"
        confirmId="confirm-delete-account"
        error={deleteError && t(deleteError.key, deleteError.vars)}
      />
      {/* ACC-019 — reinforced confirmation dialog for an account with a transaction */}
      <ConfirmationDialog
        isOpen={deleteDialog === "reinforced"}
        onCancel={handleDeleteCancel}
        onConfirm={handleDeleteConfirm}
        title={t("account.delete_confirm_title")}
        message={t("account.delete_confirm_message_non_empty", {
          name: deleteData?.name ?? "",
          holdingCount: deleteSummary?.holding_count ?? 0,
          transactionCount: deleteSummary?.transaction_count ?? 0,
        })}
        confirmLabel={t("action.delete")}
        cancelLabel={t("action.cancel")}
        variant="danger"
        confirmId="confirm-delete-account"
        error={deleteError && t(deleteError.key, deleteError.vars)}
      />
    </div>
  );
}
