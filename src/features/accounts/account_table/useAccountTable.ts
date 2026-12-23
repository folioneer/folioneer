import type { KeyboardEvent, MouseEvent } from "react";
import { useCallback, useMemo, useRef, useState } from "react";
import type { Account, AccountDeletionSummary, AccountSummary } from "@/bindings";
import { logger } from "@/lib/logger";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import type { I18nMessage } from "@/ui/format/i18n";

const UNKNOWN_ERROR: I18nMessage = { key: "error.Unknown" };

export type SortConfig = {
  key: "name" | "bank_name" | "total_global_value" | "total_unrealized_pnl" | "ytd_performance_pct";
  direction: "asc" | "desc";
};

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
  const [sortConfig, setSortConfig] = useState<SortConfig>({
    key: "name",
    direction: "asc",
  });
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

  const handleSort = useCallback((key: SortConfig["key"]) => {
    setSortConfig((prev) => ({
      key,
      direction: prev.key === key && prev.direction === "asc" ? "desc" : "asc",
    }));
  }, []);

  const handleNameKeyDown = useCallback(
    (e: KeyboardEvent) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        handleSort("name");
      }
    },
    [handleSort],
  );

  const handleBankNameKeyDown = useCallback(
    (e: KeyboardEvent) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        handleSort("bank_name");
      }
    },
    [handleSort],
  );

  const handleGlobalValueKeyDown = useCallback(
    (e: KeyboardEvent) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        handleSort("total_global_value");
      }
    },
    [handleSort],
  );

  const handleUnrealizedPnlKeyDown = useCallback(
    (e: KeyboardEvent) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        handleSort("total_unrealized_pnl");
      }
    },
    [handleSort],
  );

  const handleYtdPctKeyDown = useCallback(
    (e: KeyboardEvent) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        handleSort("ytd_performance_pct");
      }
    },
    [handleSort],
  );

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

    const byName = (a: AccountSummary, b: AccountSummary) =>
      a.name.toLowerCase().localeCompare(b.name.toLowerCase());

    return [...filtered].sort((a, b) => {
      // ACC-026 + ACC-008 — bank name with empty-string-as-null semantics:
      // empty values always sort last, independent of direction.
      if (sortConfig.key === "bank_name") {
        const av = a.bank_name;
        const bv = b.bank_name;
        if (av === "" && bv === "") return byName(a, b);
        if (av === "") return 1;
        if (bv === "") return -1;
        const cmp = av.toLowerCase().localeCompare(bv.toLowerCase());
        if (cmp === 0) return byName(a, b);
        return sortConfig.direction === "asc" ? cmp : -cmp;
      }

      // ACC-008 — nullable metric columns: null values always sort last,
      // independent of direction (so they stay at the bottom in both asc & desc).
      if (sortConfig.key === "total_unrealized_pnl" || sortConfig.key === "ytd_performance_pct") {
        const av = a[sortConfig.key];
        const bv = b[sortConfig.key];
        if (av === null && bv === null) return byName(a, b);
        if (av === null) return 1;
        if (bv === null) return -1;
        const cmp = av - bv;
        if (cmp === 0) return byName(a, b);
        return sortConfig.direction === "asc" ? cmp : -cmp;
      }

      let cmp: number;
      if (sortConfig.key === "total_global_value") {
        // ACC-008 — numeric compare on micros; ties broken by name asc for stability
        cmp = a.total_global_value - b.total_global_value;
        if (cmp === 0) cmp = byName(a, b);
      } else {
        cmp = byName(a, b);
      }
      return sortConfig.direction === "asc" ? cmp : -cmp;
    });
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
  };
}
