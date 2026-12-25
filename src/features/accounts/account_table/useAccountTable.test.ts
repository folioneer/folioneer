import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, AccountDeletionSummary, AccountSummary } from "@/bindings";
import { useAppStore } from "@/lib/store";
import { useAccountTable } from "./useAccountTable";

function makeAccount(
  id: string,
  name: string,
  total_global_value = 0,
  total_unrealized_pnl: number | null = null,
  ytd_performance_pct: number | null = null,
): AccountSummary {
  return {
    id,
    name,
    currency: "EUR",
    wrapper: null,
    holder: null,
    total_global_value,
    total_unrealized_pnl,
    ytd_performance_pct,
    archived: false,
    outdated_price_count: 0,
    created_by: null,
  };
}

const accounts: [AccountSummary, AccountSummary, AccountSummary, AccountSummary] = [
  makeAccount("1", "Alpha"),
  makeAccount("2", "Beta"),
  makeAccount("3", "Gamma"),
  makeAccount("4", "Delta"),
];

const noopDelete = vi.fn().mockResolvedValue({ error: null });
const noopAccountClick = vi.fn();

function makeEmptySummary(): AccountDeletionSummary {
  return { holding_count: 0, transaction_count: 0 };
}

function makeNonEmptySummary(holdings = 2, transactions = 5): AccountDeletionSummary {
  return { holding_count: holdings, transaction_count: transactions };
}

const noopSummary = vi.fn().mockResolvedValue({ data: makeEmptySummary(), error: null });

function makeKeyEvent(key: string): React.KeyboardEvent {
  return { key, preventDefault: vi.fn() } as unknown as React.KeyboardEvent;
}

function makeMouseEvent(): React.MouseEvent {
  return { stopPropagation: vi.fn() } as unknown as React.MouseEvent;
}

describe("useAccountTable", () => {
  // R10 — search active with no match → hasNoSearchResults true
  it("sets hasNoSearchResults when filter is active but no match", () => {
    const { result } = renderHook(() =>
      useAccountTable(accounts, "zzz", noopDelete, noopSummary, noopAccountClick),
    );
    expect(result.current.hasNoSearchResults).toBe(true);
    expect(result.current.isEmpty).toBe(false);
  });

  // R11 — empty list with no filter → isEmpty true
  it("sets isEmpty when list is empty and no search is active", () => {
    const { result } = renderHook(() =>
      useAccountTable([], "", noopDelete, noopSummary, noopAccountClick),
    );
    expect(result.current.isEmpty).toBe(true);
    expect(result.current.hasNoSearchResults).toBe(false);
  });

  // R10 / R11 — empty list with active filter → hasNoSearchResults (not isEmpty)
  it("sets hasNoSearchResults (not isEmpty) when list is empty but filter is active", () => {
    const { result } = renderHook(() =>
      useAccountTable([], "something", noopDelete, noopSummary, noopAccountClick),
    );
    expect(result.current.hasNoSearchResults).toBe(true);
    expect(result.current.isEmpty).toBe(false);
  });

  it("handleRowKeyDown calls onAccountClick on Enter", () => {
    const onClick = vi.fn();
    const { result } = renderHook(() =>
      useAccountTable(accounts, "", noopDelete, noopSummary, onClick),
    );
    const e = makeKeyEvent("Enter");

    act(() => result.current.handleRowKeyDown(e, "2"));

    expect(e.preventDefault).toHaveBeenCalled();
    expect(onClick).toHaveBeenCalledWith("2");
  });

  it("handleRowKeyDown calls onAccountClick on Space", () => {
    const onClick = vi.fn();
    const { result } = renderHook(() =>
      useAccountTable(accounts, "", noopDelete, noopSummary, onClick),
    );
    const e = makeKeyEvent(" ");

    act(() => result.current.handleRowKeyDown(e, "3"));

    expect(onClick).toHaveBeenCalledWith("3");
  });

  it("handleRowKeyDown ignores other keys", () => {
    const onClick = vi.fn();
    const { result } = renderHook(() =>
      useAccountTable(accounts, "", noopDelete, noopSummary, onClick),
    );
    const e = makeKeyEvent("Tab");

    act(() => result.current.handleRowKeyDown(e, "1"));

    expect(e.preventDefault).not.toHaveBeenCalled();
    expect(onClick).not.toHaveBeenCalled();
  });

  it("handleEditClick stops propagation and gives the account whole; handleEditClose clears it", async () => {
    const account: Account = {
      id: "1",
      name: "Alpha",
      bank_name: "Fortuneo",
      currency: "EUR",
      management_fees_enabled: true,
      country: "DE",
      wrapper: "de_bav",
      cost_basis_method: "Fifo",
      profile_id: "p-parent",
      holder: "Claire",
    };
    useAppStore.setState({ accounts: [account] });
    const { result } = renderHook(() =>
      useAccountTable(accounts, "", noopDelete, noopSummary, noopAccountClick),
    );
    const e = makeMouseEvent();

    await act(async () => result.current.handleEditClick(e, accounts[0]));

    expect(e.stopPropagation).toHaveBeenCalled();
    expect(result.current.editData).toEqual(account);

    act(() => result.current.handleEditClose());
    expect(result.current.editData).toBeNull();
    useAppStore.setState({ accounts: [] });
  });

  // F29 — a read asked for by one row never replaces the form another row opened since.
  it("keeps the form of the last row asked for when an earlier row's read ends late", async () => {
    const [first, second] = ["1", "2"].map((id) => ({
      id,
      name: id,
      bank_name: "",
      currency: "EUR",
      management_fees_enabled: false,
    })) as [Account, Account];
    let readEnds = () => {};
    const fetchAccounts = () =>
      new Promise<void>((resolve) => {
        readEnds = resolve;
      });
    useAppStore.setState({ accounts: [second], fetchAccounts });
    const { result } = renderHook(() =>
      useAccountTable(accounts, "", noopDelete, noopSummary, noopAccountClick),
    );

    act(() => void result.current.handleEditClick(makeMouseEvent(), accounts[0]));
    await act(async () => result.current.handleEditClick(makeMouseEvent(), accounts[1]));
    useAppStore.setState({ accounts: [first, second] });
    await act(async () => readEnds());

    expect(result.current.editData?.id).toBe("2");
    useAppStore.setState({ accounts: [] });
  });

  // ACC-011 — spaces alone are no search: every account shows.
  it("lists every account for a search of spaces, and ignores the spaces around a term", () => {
    const { result, rerender } = renderHook(
      ({ term }) => useAccountTable(accounts, term, noopDelete, noopSummary, noopAccountClick),
      { initialProps: { term: "   " } },
    );
    expect(result.current.filteredAccounts).toHaveLength(accounts.length);
    expect(result.current.hasNoSearchResults).toBe(false);

    rerender({ term: " beta " });
    expect(result.current.filteredAccounts.map((a) => a.name)).toEqual(["Beta"]);
  });

  // ACC-018 — empty account: handleDeleteClick fetches summary and opens standard dialog
  it("handleDeleteClick fetches summary and sets deleteData (empty account)", async () => {
    const getSummary = vi.fn().mockResolvedValue({ data: makeEmptySummary(), error: null });
    const { result } = renderHook(() =>
      useAccountTable(accounts, "", noopDelete, getSummary, noopAccountClick),
    );
    const e = makeMouseEvent();

    await act(async () => {
      await result.current.handleDeleteClick(e, "1", "Alpha");
    });

    expect(e.stopPropagation).toHaveBeenCalled();
    expect(getSummary).toHaveBeenCalledWith("1");
    expect(result.current.deleteData).toEqual({ id: "1", name: "Alpha" });
    expect(result.current.deleteSummary).toEqual(makeEmptySummary());
  });

  // ACC-019 — an account with history: the dialog carries the counts
  it("handleDeleteClick sets non-empty deleteSummary for reinforced dialog (ACC-019)", async () => {
    const summary = makeNonEmptySummary(3, 7);
    const getSummary = vi.fn().mockResolvedValue({ data: summary, error: null });
    const { result } = renderHook(() =>
      useAccountTable(accounts, "", noopDelete, getSummary, noopAccountClick),
    );

    await act(async () => {
      await result.current.handleDeleteClick(makeMouseEvent(), "2", "Beta");
    });

    expect(result.current.deleteData).toEqual({ id: "2", name: "Beta" });
    expect(result.current.deleteSummary?.holding_count).toBe(3);
    expect(result.current.deleteSummary?.transaction_count).toBe(7);
  });

  // ACC-019A — the counts cannot be read: no dialog opens, the failure is told above the table
  it("handleDeleteClick shows actionError and does not open dialog when summary fetch fails", async () => {
    const failure = { key: "error.Unknown" };
    const getSummary = vi.fn().mockResolvedValue({ data: null, error: failure });
    const { result } = renderHook(() =>
      useAccountTable(accounts, "", noopDelete, getSummary, noopAccountClick),
    );

    await act(async () => {
      await result.current.handleDeleteClick(makeMouseEvent(), "1", "Alpha");
    });

    expect(result.current.deleteData).toBeNull();
    expect(result.current.actionError).toEqual(failure);
    expect(result.current.deleteDialog).toBeNull();

    act(() => result.current.setActionError(null));
    expect(result.current.actionError).toBeNull();
  });

  // ACC-018 / ACC-019 (owner, 2026-11-28, #446) — the reinforced dialog opens as soon as the
  // account has a transaction, every position closed included; the standard one only for an
  // account never used.
  it("opens the reinforced dialog for an account with transactions and no open position", async () => {
    const getSummary = vi.fn().mockResolvedValue({ data: makeNonEmptySummary(0, 4), error: null });
    const { result } = renderHook(() =>
      useAccountTable(accounts, "", noopDelete, getSummary, noopAccountClick),
    );

    await act(async () => {
      await result.current.handleDeleteClick(makeMouseEvent(), "2", "Beta");
    });

    expect(result.current.deleteDialog).toBe("reinforced");
  });

  it("opens the standard dialog for an account never used", async () => {
    const getSummary = vi.fn().mockResolvedValue({ data: makeEmptySummary(), error: null });
    const { result } = renderHook(() =>
      useAccountTable(accounts, "", noopDelete, getSummary, noopAccountClick),
    );
    expect(result.current.deleteDialog).toBeNull();

    await act(async () => {
      await result.current.handleDeleteClick(makeMouseEvent(), "1", "Alpha");
    });

    expect(result.current.deleteDialog).toBe("standard");
  });

  // ACC-014 (#446) — a refused delete keeps its dialog open and is told inside it, not in
  // the table's alert behind it; cancelling clears it.
  it("keeps the dialog open with the refusal inside it when the delete fails", async () => {
    const refused = { key: "error.DatabaseError" };
    const deleteAccount = vi.fn().mockResolvedValue({ error: refused });
    const getSummary = vi.fn().mockResolvedValue({ data: makeEmptySummary(), error: null });
    const { result } = renderHook(() =>
      useAccountTable(accounts, "", deleteAccount, getSummary, noopAccountClick),
    );

    await act(async () => {
      await result.current.handleDeleteClick(makeMouseEvent(), "1", "Alpha");
    });
    await act(async () => {
      await result.current.handleDeleteConfirm();
    });

    expect(result.current.deleteData).toEqual({ id: "1", name: "Alpha" });
    expect(result.current.deleteError).toEqual(refused);
    expect(result.current.actionError).toBeNull();

    act(() => result.current.handleDeleteCancel());
    expect(result.current.deleteError).toBeNull();
  });

  it("handleDeleteCancel clears deleteData and deleteSummary", async () => {
    const getSummary = vi.fn().mockResolvedValue({ data: makeEmptySummary(), error: null });
    const { result } = renderHook(() =>
      useAccountTable(accounts, "", noopDelete, getSummary, noopAccountClick),
    );

    await act(async () => {
      await result.current.handleDeleteClick(makeMouseEvent(), "1", "Alpha");
    });
    act(() => result.current.handleDeleteCancel());

    expect(result.current.deleteData).toBeNull();
    expect(result.current.deleteSummary).toBeNull();
  });
});

// ACC-026 — bank name resolved from the account catalog; empty string means
// unset (empty-string-as-null semantics).
describe("useAccountTable — bank name column (ACC-026, ACC-008)", () => {
  function makeCatalogAccount(id: string, name: string, bank_name: string): Account {
    return {
      id,
      name,
      bank_name,
      currency: "EUR",
      wrapper: null,
      holder: null,
      management_fees_enabled: false,
    };
  }

  const bankAccounts: [AccountSummary, AccountSummary, AccountSummary] = [
    makeAccount("a", "Alpha"),
    makeAccount("b", "Beta"),
    makeAccount("c", "Gamma"),
  ];

  beforeEach(() => {
    useAppStore.setState({
      accounts: [
        makeCatalogAccount("a", "Alpha", "Fortuneo"),
        makeCatalogAccount("b", "Beta", "Boursorama"),
        makeCatalogAccount("c", "Gamma", ""),
      ],
    });
  });

  afterEach(() => {
    useAppStore.setState({ accounts: [] });
  });

  it("exposes each row's bank name resolved from the account catalog", () => {
    const { result } = renderHook(() =>
      useAccountTable(bankAccounts, "", noopDelete, noopSummary, noopAccountClick),
    );

    const bankNamesByAccountId = Object.fromEntries(
      result.current.filteredAccounts.map((a) => [a.id, a.bank_name]),
    );
    expect(bankNamesByAccountId).toEqual({ a: "Fortuneo", b: "Boursorama", c: "" });
  });

  it("falls back to empty string when the catalog has no entry for the account", () => {
    useAppStore.setState({ accounts: [] });
    const { result } = renderHook(() =>
      useAccountTable(bankAccounts, "", noopDelete, noopSummary, noopAccountClick),
    );

    expect(result.current.filteredAccounts.every((a) => a.bank_name === "")).toBe(true);
  });
});
