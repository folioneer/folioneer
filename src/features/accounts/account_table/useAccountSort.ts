import type { KeyboardEvent } from "react";
import { useCallback, useMemo, useState } from "react";
import type { AccountSummary } from "@/bindings";

export type SortConfig = {
  key: "name" | "bank_name" | "total_global_value" | "total_unrealized_pnl" | "ytd_performance_pct";
  direction: "asc" | "desc";
};

/** A row of the table: the summary with its bank's name, empty when unset (ACC-026). */
type SortableAccount = AccountSummary & { bank_name: string };

const byName = (a: AccountSummary, b: AccountSummary) =>
  a.name.toLowerCase().localeCompare(b.name.toLowerCase());

/** `accounts` in the order `sortConfig` asks, the given list left as it is (ACC-008). */
export function sortAccounts(
  accounts: SortableAccount[],
  sortConfig: SortConfig,
): SortableAccount[] {
  return [...accounts].sort((a, b) => {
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
}

/** The column the accounts are sorted by, and what a click or a key on a heading does. */
export function useAccountSort() {
  const [sortConfig, setSortConfig] = useState<SortConfig>({
    key: "name",
    direction: "asc",
  });

  const handleSort = useCallback((key: SortConfig["key"]) => {
    setSortConfig((prev) => ({
      key,
      direction: prev.key === key && prev.direction === "asc" ? "desc" : "asc",
    }));
  }, []);

  const keyHandlers = useMemo(() => {
    const sortOnKey = (key: SortConfig["key"]) => (e: KeyboardEvent) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        handleSort(key);
      }
    };
    return {
      handleNameKeyDown: sortOnKey("name"),
      handleBankNameKeyDown: sortOnKey("bank_name"),
      handleGlobalValueKeyDown: sortOnKey("total_global_value"),
      handleUnrealizedPnlKeyDown: sortOnKey("total_unrealized_pnl"),
      handleYtdPctKeyDown: sortOnKey("ytd_performance_pct"),
    };
  }, [handleSort]);

  return { sortConfig, handleSort, ...keyHandlers };
}
