import { X } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { Button } from "@/ui/components/button/Button";
import { IconButton } from "@/ui/components/button/IconButton";
import { EditAccountModal } from "../edit_account_modal/EditAccountModal";
import { wrapperLabel } from "../shared/presenter";
import { useAccountSummaries } from "../useAccountSummaries";
import { useAccounts } from "../useAccounts";
import { useWrapperLists } from "../useWrapperLists";
import { AccountHolderFilter } from "./AccountHolderFilter";
import { AccountRow } from "./AccountRow";
import { AccountTableDialogs } from "./AccountTableDialogs";
import { AccountTableHead } from "./AccountTableHead";
import { DraggedAccount } from "./DraggedAccount";
import { OutdatedPricesDialog } from "./OutdatedPricesDialog";
import { PortfolioTotalRow } from "./PortfolioTotalRow";
import { useAccountArchiving } from "./useAccountArchiving";
import { useAccountMoves } from "./useAccountMoves";
import { useAccountOrder } from "./useAccountOrder";
import { useAccountTable } from "./useAccountTable";
import { useOutdatedPrices } from "./useOutdatedPrices";

interface AccountTableProps {
  searchTerm: string;
  /** Whether the archived accounts are listed. */
  showArchived: boolean;
  /** ACD-010 — callback when the user clicks an account row (excluding action buttons). */
  onAccountClick: (accountId: string) => void;
  /** MKT-209 — opens an account on one of its holdings. */
  onHoldingOpen: (accountId: string, assetId: string) => void;
}

export function AccountTable({
  searchTerm,
  showArchived,
  onAccountClick,
  onHoldingOpen,
}: AccountTableProps) {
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
    outdatedPrices,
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

  const { ordered, move, canMove } = useAccountOrder(summaries);
  const table = useAccountTable(
    ordered,
    searchTerm,
    deleteAccount,
    getAccountDeletionSummary,
    onAccountClick,
    showArchived,
  );
  const {
    filteredAccounts,
    handleRowKeyDown,
    handleEditClick,
    handleEditClose,
    handleDeleteClick,
    isEmpty,
    isAllArchived,
    hasNoSearchResults,
    fetchingSummaryFor,
    editData,
    actionError,
    setActionError,
    readOnly,
  } = table;
  // ACC-007 (#1389, the validated mock) — nothing moves while only some accounts are shown.
  const isMovable = canMove && !readOnly && holder === null && searchTerm.trim().length === 0;
  const moves = useAccountMoves(filteredAccounts, isMovable, move);
  const dragged = filteredAccounts.find(({ id }) => id === moves.drag?.id);
  const archiving = useAccountArchiving(setActionError);
  const outdated = useOutdatedPrices(outdatedPrices);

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
      <AccountHolderFilter holders={holders} holder={holder} onChoose={setHolder} />
      <table className="w-full border-collapse">
        <AccountTableHead readOnly={readOnly} />
        <tbody ref={moves.rows}>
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
            filteredAccounts.map((account) => (
              <AccountRow
                key={account.id}
                account={account}
                wrapper={labelOf(account.wrapper)}
                readOnly={readOnly}
                isDeleteOpening={fetchingSummaryFor === account.id}
                isDragged={dragged?.id === account.id}
                landing={moves.landingOn(account.id)}
                onHandlePress={moves.onHandlePress}
                onOpen={onAccountClick}
                onKeyDown={(e, id) => {
                  if (!moves.moveByKey(e, id)) handleRowKeyDown(e, id);
                }}
                onEdit={handleEditClick}
                onDelete={handleDeleteClick}
                onArchive={archiving.ask}
                onUnarchive={archiving.unarchive}
              />
            ))
          )}
        </tbody>
        {showPortfolioTotal && portfolioTotal && (
          <PortfolioTotalRow
            total={portfolioTotal}
            readOnly={readOnly}
            onOpenOutdated={outdated.open}
          />
        )}
      </table>

      {moves.drag && dragged && <DraggedAccount drag={moves.drag} name={dragged.name} />}

      <OutdatedPricesDialog
        isOpen={outdated.isOpen}
        rows={outdated.rows}
        onClose={outdated.close}
        onHoldingOpen={onHoldingOpen}
      />

      <EditAccountModal isOpen={!!editData} onClose={handleEditClose} account={editData} />

      <AccountTableDialogs archiving={archiving} deletion={table} />
    </div>
  );
}
