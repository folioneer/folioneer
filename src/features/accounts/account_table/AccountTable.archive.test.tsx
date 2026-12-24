import { fireEvent, render, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AccountSummary } from "@/bindings";
import { AccountTable } from "./AccountTable";

// #1223 — the archived accounts of the list and the dialog that archives, rendered for real.
const translation = vi.hoisted(() => ({
  t: (key: string) => key,
  i18n: { language: "en" },
}));
vi.mock("react-i18next", () => ({ useTranslation: () => translation }));

const summary = (id: string, archived: boolean): AccountSummary => ({
  holder: null,
  id,
  name: `Account ${id}`,
  currency: "EUR",
  wrapper: null,
  total_global_value: 0,
  total_unrealized_pnl: null,
  ytd_performance_pct: null,
  archived,
  outdated_price_count: 0,
  created_by: null,
});
let summaries: AccountSummary[] = [];
vi.mock("../useAccountSummaries", () => ({
  useAccountSummaries: () => ({
    summaries,
    holders: [],
    portfolioTotal: null,
    outdatedPrices: [],
    isLoading: false,
    error: null,
    refetch: vi.fn(),
  }),
}));

const archiveAccount = vi.hoisted(() => vi.fn());
const unarchiveAccount = vi.hoisted(() => vi.fn());
vi.mock("../useAccounts", () => ({
  useAccounts: () => ({
    deleteAccount: vi.fn(),
    getAccountDeletionSummary: vi.fn(),
    archiveAccount,
    unarchiveAccount,
  }),
}));
vi.mock("../edit_account_modal/EditAccountModal", () => ({ EditAccountModal: () => null }));
vi.mock("../useWrapperLists", () => ({ useWrapperLists: () => null }));

const $ = (selector: string) => document.querySelector(selector);
const click = (selector: string) => fireEvent.click($(selector) as Element);
const onAccountClick = vi.fn();
const show = (showArchived: boolean) =>
  render(
    <AccountTable
      searchTerm=""
      showArchived={showArchived}
      onAccountClick={onAccountClick}
      onHoldingOpen={vi.fn()}
    />,
  );

describe("AccountTable — archived accounts (ACC-060 to ACC-065)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    summaries = [summary("open", false), summary("old", true)];
  });

  it("lists an archived account only when asked", () => {
    const { unmount } = show(false);
    expect($("#account-row-open")).not.toBeNull();
    expect($("#account-row-old")).toBeNull();
    unmount();
    show(true);
    expect($("#account-archived-old")?.textContent).toBe("account.badge_archived");
    expect($("#account-archived-open")).toBeNull();
  });

  it("says that every account is archived, never that there is none", () => {
    summaries = [summary("old", true)];
    show(false);
    expect($("#account-table-all-archived")?.textContent).toBe("account.all_archived");
  });

  it("offers neither edit nor deletion on an archived account", () => {
    show(true);
    expect(($("#action-edit-account-old") as HTMLButtonElement).disabled).toBe(true);
    expect(($("#action-delete-account-old") as HTMLButtonElement).disabled).toBe(true);
    expect(($("#action-edit-account-open") as HTMLButtonElement).disabled).toBe(false);
  });

  it("archives once confirmed, without opening the account", async () => {
    archiveAccount.mockResolvedValue({ error: null });
    show(false);
    click("#action-archive-account-open");
    expect(archiveAccount).not.toHaveBeenCalled();
    click("#confirm-archive-account");
    await waitFor(() => expect($("#confirm-archive-account-dialog")).toBeNull());
    expect(archiveAccount).toHaveBeenCalledWith("open");
    expect(onAccountClick).not.toHaveBeenCalled();
  });

  // #1199 — a double click on the confirmation archives once.
  it("archives once for a double click on its confirmation", () => {
    archiveAccount.mockReturnValue(new Promise(() => {}));
    show(false);
    click("#action-archive-account-open");
    click("#confirm-archive-account");
    click("#confirm-archive-account");
    expect(archiveAccount).toHaveBeenCalledTimes(1);
  });

  it("tells inside the dialog that the account must be emptied first", async () => {
    archiveAccount.mockResolvedValue({ error: { key: "error.AccountNotEmpty" } });
    show(false);
    click("#action-archive-account-open");
    click("#confirm-archive-account");
    await waitFor(() =>
      expect($("#confirm-archive-account-error")?.textContent).toBe("error.AccountNotEmpty"),
    );
    expect($("#confirm-archive-account-dialog")).not.toBeNull();
  });

  it("unarchives at once, a refusal told above the list", async () => {
    unarchiveAccount.mockResolvedValue({ error: { key: "error.AccountNotFound" } });
    show(true);
    click("#action-unarchive-account-old");
    await waitFor(() => expect($('[role="alert"]')?.textContent).toBe("error.AccountNotFound"));
    expect(unarchiveAccount).toHaveBeenCalledWith("old");
    expect(onAccountClick).not.toHaveBeenCalled();
  });
});
