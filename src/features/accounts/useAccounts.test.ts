import { renderHook } from "@testing-library/react";
import { act } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  Account,
  AccountDeletionSummary,
  CreateAccountDTO,
  UpdateAccountDTO,
} from "@/bindings";
import { useAppStore } from "@/lib/store";
import type { I18nMessage } from "@/ui/format/i18n";

const { mockAddAccount, mockUpdateAccount, mockDeleteAccount, mockArchive, mockGetSummary } =
  vi.hoisted(() => ({
    mockAddAccount: vi.fn(),
    mockUpdateAccount: vi.fn(),
    mockDeleteAccount: vi.fn(),
    mockArchive: vi.fn(),
    mockGetSummary: vi.fn(),
  }));

vi.mock("./gateway", () => ({
  accountGateway: {
    addAccount: mockAddAccount,
    updateAccount: mockUpdateAccount,
    deleteAccount: mockDeleteAccount,
    archiveAccount: mockArchive,
    unarchiveAccount: mockArchive,
    getAccountDeletionSummary: mockGetSummary,
    getAccounts: vi.fn(),
  },
}));

vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn() },
}));

const { useAccounts } = await import("./useAccounts");

const makeAccount = (): Account => ({
  id: "acc-1",
  name: "My Account",
  bank_name: "",
  currency: "EUR",
  management_fees_enabled: false,
});

describe("useAccounts", () => {
  beforeEach(() => {
    mockAddAccount.mockReset();
    mockUpdateAccount.mockReset();
    mockDeleteAccount.mockReset();
    mockGetSummary.mockReset();
    // Override store fetchAccounts so mutations don't hit the gateway.
    useAppStore.setState({
      accounts: [] as Account[],
      isLoadingAccounts: false,
      accountsError: null,
      fetchAccounts: vi.fn(),
    });
  });

  // ── addAccount ────────────────────────────────────────────────────────────────

  it("addAccount returns data on success", async () => {
    const account = makeAccount();
    mockAddAccount.mockResolvedValue({ status: "ok", data: account });
    const { result } = renderHook(() => useAccounts());
    let ret: { data: Account | null; error: I18nMessage | null } = {
      data: null,
      error: null,
    };
    const dto: CreateAccountDTO = {
      name: "My Account",
      bank_name: "",
      currency: "EUR",
      management_fees_enabled: false,
      country: null,
      wrapper: null,
    };
    await act(async () => {
      ret = await result.current.addAccount(dto);
    });
    expect(mockAddAccount).toHaveBeenCalledWith(dto);
    expect(ret.data).toEqual(account);
    expect(ret.error).toBeNull();
  });

  it("addAccount returns NameAlreadyExists error code on conflict", async () => {
    mockAddAccount.mockResolvedValue({
      status: "error",
      error: { code: "NameAlreadyExists" },
    });
    const { result } = renderHook(() => useAccounts());
    let ret: { data: Account | null; error: I18nMessage | null } = {
      data: null,
      error: null,
    };
    await act(async () => {
      ret = await result.current.addAccount({
        name: "Dup",
        bank_name: "",
        currency: "EUR",
        management_fees_enabled: false,
        country: null,
        wrapper: null,
      });
    });
    expect(ret.error).toEqual({ key: "error.NameAlreadyExists" });
  });

  // ── updateAccount ─────────────────────────────────────────────────────────────

  it("updateAccount returns data on success", async () => {
    const account = makeAccount();
    mockUpdateAccount.mockResolvedValue({ status: "ok", data: account });
    const { result } = renderHook(() => useAccounts());
    let ret: { data: Account | null; error: I18nMessage | null } = {
      data: null,
      error: null,
    };
    const dto: UpdateAccountDTO = {
      id: "acc-1",
      name: "Renamed",
      bank_name: "",
      currency: "EUR",
      management_fees_enabled: false,
      country: null,
      wrapper: null,
    };
    await act(async () => {
      ret = await result.current.updateAccount(dto);
    });
    expect(mockUpdateAccount).toHaveBeenCalledWith(dto);
    expect(ret.data).toEqual(account);
  });

  it("updateAccount returns NameAlreadyExists error code on conflict", async () => {
    mockUpdateAccount.mockResolvedValue({
      status: "error",
      error: { code: "NameAlreadyExists" },
    });
    const { result } = renderHook(() => useAccounts());
    let ret: { data: Account | null; error: I18nMessage | null } = {
      data: null,
      error: null,
    };
    await act(async () => {
      ret = await result.current.updateAccount({
        id: "acc-1",
        name: "Dup",
        bank_name: "",
        currency: "EUR",
        management_fees_enabled: false,
        country: null,
        wrapper: null,
      });
    });
    expect(ret.error).toEqual({ key: "error.NameAlreadyExists" });
  });

  // ACC-060 / ACC-063 — done, refused, or failed.
  it.each(["archiveAccount", "unarchiveAccount"] as const)(
    "%s reports its refusal",
    async (action) => {
      const { result } = renderHook(() => useAccounts());
      mockArchive.mockResolvedValueOnce({ status: "ok", data: makeAccount() });
      expect(await result.current[action]("acc-1")).toEqual({ error: null });
      mockArchive.mockResolvedValueOnce({ status: "error", error: { code: "AccountNotEmpty" } });
      expect(await result.current[action]("acc-1")).toEqual({
        error: { key: "error.AccountNotEmpty" },
      });
      mockArchive.mockRejectedValueOnce(new Error("gone"));
      expect(await result.current[action]("acc-1")).toEqual({ error: { key: "error.Unknown" } });
    },
  );

  // ── deleteAccount ─────────────────────────────────────────────────────────────

  it("deleteAccount returns null error on success", async () => {
    mockDeleteAccount.mockResolvedValue({ status: "ok", data: null });
    const { result } = renderHook(() => useAccounts());
    let ret: { error: I18nMessage | null } = { error: { key: "sentinel" } };
    await act(async () => {
      ret = await result.current.deleteAccount("acc-1");
    });
    expect(mockDeleteAccount).toHaveBeenCalledWith("acc-1");
    expect(ret.error).toBeNull();
  });

  it("deleteAccount returns mapped DatabaseError on failure", async () => {
    mockDeleteAccount.mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });
    const { result } = renderHook(() => useAccounts());
    let ret: { error: I18nMessage | null } = { error: null };
    await act(async () => {
      ret = await result.current.deleteAccount("acc-1");
    });
    expect(ret.error).toEqual({ key: "error.DatabaseError" });
  });

  it("deleteAccount falls back to UNKNOWN_ERROR when gateway throws", async () => {
    mockDeleteAccount.mockRejectedValue(new Error("boom"));
    const { result } = renderHook(() => useAccounts());
    let ret: { error: I18nMessage | null } = { error: null };
    await act(async () => {
      ret = await result.current.deleteAccount("acc-1");
    });
    expect(ret.error).toEqual({ key: "error.Unknown" });
  });

  // ── getAccountDeletionSummary ─────────────────────────────────────────────────

  it("getAccountDeletionSummary returns summary on success", async () => {
    const summary: AccountDeletionSummary = {
      holding_count: 2,
      transaction_count: 5,
      fee_schedule_count: 0,
      transfers: [],
    };
    mockGetSummary.mockResolvedValue({ status: "ok", data: summary });
    const { result } = renderHook(() => useAccounts());
    let ret: { data: AccountDeletionSummary | null; error: I18nMessage | null } = {
      data: null,
      error: null,
    };
    await act(async () => {
      ret = await result.current.getAccountDeletionSummary("acc-1");
    });
    expect(mockGetSummary).toHaveBeenCalledWith("acc-1");
    expect(ret.data).toEqual(summary);
    expect(ret.error).toBeNull();
  });

  it("getAccountDeletionSummary returns error code on failure", async () => {
    mockGetSummary.mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });
    const { result } = renderHook(() => useAccounts());
    let ret: { data: AccountDeletionSummary | null; error: I18nMessage | null } = {
      data: null,
      error: null,
    };
    await act(async () => {
      ret = await result.current.getAccountDeletionSummary("missing");
    });
    expect(ret.error).toEqual({ key: "error.DatabaseError" });
  });
});
