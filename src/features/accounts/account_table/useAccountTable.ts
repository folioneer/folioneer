import type { KeyboardEvent, MouseEvent } from "react";
import { useCallback, useMemo, useRef, useState } from "react";
import type { Account, AccountDeletionSummary, AccountSummary } from "@/bindings";
import { logger } from "@/lib/logger";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import type { I18nMessage } from "@/ui/format/i18n";
import { sortAccounts, useAccountSort } from "./useAccountSort";

const UNKNOWN_ERROR: I18nMessage = { key: "error.Unknown" };

export function useAccountTable(
  summaries: AccountSummary[],
  searchTerm: string,
  deleteAccount: (id: string) => Promise<{ error: I18nMessage | null }>,
  getAccountDeletionSummary: (
    id: string,
  ) => Promise<{ data: AccountDeletionSummary | null; error: I18nMessage | null }>,
  onAccountClick: (accountId: string) => void,
  showArchived = false,
) {
  // #1223 (the validated mock) — an archived account is listed only when asked.
  const accounts = useMemo(
    () => (showArchived ? summaries : summaries.filter((a) => !a.archived)),
    [summaries, showArchived],
  );
  const sort = useAccountSort();
  const { sortConfig } = sort;
  const [deleteData, setDeleteData] = useState<{
    id: string;
    name: string;
  } | null>(null);
  const [deleteSummary, setDeleteSummary] = useState<AccountDeletionSummary | null>(null);
  const [fetchingSummaryFor, setFetchingSummaryFor] = useState<string | null>(null);
  const [editData, setEditData] = useState<Account | null>(null);
  const [actionError, setActionError] = useState<I18nMessage | null>(null);
  // ACC-014 — a refused delete is told inside its dialog, which stays open.
  const [deleteError, setDeleteError] = useState<I18nMessage | null>(null);

  const handleRowKeyDown = useCallback(
    (e: KeyboardEvent, accountId: string) => {
      // The key pressed on a button of the row is the button's.
      if (e.target !== e.currentTarget) return;
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        onAccountClick(accountId);
      }
    },
    [onAccountClick],
  );

  const storeAccounts = useAppStore((state) => state.accounts);
  const fetchAccounts = useAppStore((state) => state.fetchAccounts);
  // DEM-020 — in the demo, no row offers an edit or a deletion.
  const readOnly = useAppStore(selectDemoOpen);

  // ACC-026 — the summaries DTO does not carry bank_name; it is resolved from
  // the loaded account catalog by account id.
  const bankNameByAccountId = useMemo(() => {
    const lookup = new Map<string, string>();
    for (const catalogAccount of storeAccounts) {
      lookup.set(catalogAccount.id, catalogAccount.bank_name);
    }
    return lookup;
  }, [storeAccounts]);

  // F29 — the form is the last row's asked for, whichever read ends first.
  const latestEdit = useRef(0);
  const handleEditClick = useCallback(
    async (e: MouseEvent, { id }: AccountSummary) => {
      e.stopPropagation();
      const asked = ++latestEdit.current;
      setActionError(null);
      // ACC-017 — the form gets the account whole, never rebuilt from its row: an edit must not
      // clear what it did not show. One the catalog lacks is read again, else not edited.
      let account = storeAccounts.find((a) => a.id === id);
      if (!account) {
        try {
          await fetchAccounts();
        } catch (err) {
          logger.error("[useAccountTable] the accounts could not be read", { err });
        }
        if (asked !== latestEdit.current) return;
        account = useAppStore.getState().accounts.find((a) => a.id === id);
      }
      if (account) setEditData(account);
      else setActionError(UNKNOWN_ERROR);
    },
    [storeAccounts, fetchAccounts],
  );

  const handleEditClose = useCallback(() => setEditData(null), []);

  const handleDeleteClick = useCallback(
    async (e: MouseEvent, id: string, name: string) => {
      e.stopPropagation();
      setFetchingSummaryFor(id);
      setActionError(null);
      setDeleteError(null);
      const result = await getAccountDeletionSummary(id);
      setFetchingSummaryFor(null);
      if (result.error) {
        setActionError(result.error);
        return;
      }
      if (!result.data) {
        setActionError(UNKNOWN_ERROR);
        return;
      }
      setDeleteSummary(result.data);
      setDeleteData({ id, name });
    },
    [getAccountDeletionSummary],
  );

  const handleDeleteCancel = useCallback(() => {
    setDeleteData(null);
    setDeleteSummary(null);
    setDeleteError(null);
  }, []);

  const handleDeleteConfirm = useCallback(async () => {
    if (!deleteData) return;
    setDeleteError(null);
    const result = await deleteAccount(deleteData.id);
    if (result.error) {
      // ACC-014 — the dialog stays open and tells the refusal itself.
      setDeleteError(result.error);
    } else {
      setDeleteData(null);
      setDeleteSummary(null);
    }
  }, [deleteData, deleteAccount]);

  const sortedAndFilteredAccounts = useMemo(() => {
    const term = searchTerm.trim().toLowerCase();
    const filtered = accounts
      .filter((a) => a.name.toLowerCase().includes(term))
      .map((a) => ({ ...a, bank_name: bankNameByAccountId.get(a.id) ?? "" }));

    return sortAccounts(filtered, sortConfig);
  }, [accounts, searchTerm, sortConfig, bankNameByAccountId]);

  // ACC-018 / ACC-019 — an account with a transaction, every position closed included,
  // gets the reinforced dialog; one never used, the standard one.
  const deleteDialog: "standard" | "reinforced" | null =
    deleteData && deleteSummary
      ? deleteSummary.transaction_count > 0
        ? "reinforced"
        : "standard"
      : null;

  // ACC-012 — no accounts exist and no search is active
  const isEmpty = summaries.length === 0 && searchTerm.trim().length === 0;

  // #1223 — every account is archived and hidden: the list says so, never that there is none.
  const isAllArchived = !isEmpty && accounts.length === 0 && searchTerm.trim().length === 0;

  // ACC-011 — search is active but no results match
  const hasNoSearchResults = searchTerm.trim().length > 0 && sortedAndFilteredAccounts.length === 0;

  return {
    sortedAndFilteredAccounts,
    ...sort,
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
  };
}
