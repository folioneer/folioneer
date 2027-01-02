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
/** Opens the row's list of other actions, then chooses one. */
const choose = (action: string, id: string) => {
  click(`#action-menu-account-${id}`);
  click(`#action-${action}-account-${id}`);
};
const onAccountClick = vi.fn();
const show = (showArchived: boolean) =>
  render(
    <AccountTable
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

  // ACC-061 — it is deleted as any other.
  it("offers no edit on an archived account, and its deletion", () => {
    show(true);
    expect(($("#action-edit-account-old") as HTMLButtonElement).disabled).toBe(true);
    expect(($("#action-edit-account-open") as HTMLButtonElement).disabled).toBe(false);
    click("#action-menu-account-old");
    expect(($("#action-delete-account-old") as HTMLButtonElement).disabled).toBe(false);
  });

  // #1634 (the validated mock) — the list names them; neither is an icon of the row.
  it("names the archiving and the deletion in the row's list, the unarchiving once archived", () => {
    show(true);
    const listed = (id: string) => {
      expect($(`#account-row-${id} [id^="action-delete"]`)).toBeNull();
      click(`#action-menu-account-${id}`);
      const names = [...document.querySelectorAll('[role="menuitem"]')].map((i) => i.textContent);
      click(`#action-menu-account-${id}-backdrop`);
      return names;
    };
    expect(listed("open")).toEqual(["account.action_archive", "action.delete"]);
    expect(listed("old")).toEqual(["account.action_unarchive", "action.delete"]);
    expect(onAccountClick).not.toHaveBeenCalled();
  });

  it("archives once confirmed, without opening the account", async () => {
    archiveAccount.mockResolvedValue({ error: null });
    show(false);
    choose("archive", "open");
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
    choose("archive", "open");
    click("#confirm-archive-account");
    click("#confirm-archive-account");
    expect(archiveAccount).toHaveBeenCalledTimes(1);
  });

  it("tells inside the dialog that the account must be emptied first", async () => {
    archiveAccount.mockResolvedValue({ error: { key: "error.AccountNotEmpty" } });
    show(false);
    choose("archive", "open");
    click("#confirm-archive-account");
    await waitFor(() =>
      expect($("#confirm-archive-account-error")?.textContent).toBe("error.AccountNotEmpty"),
    );
    expect($("#confirm-archive-account-dialog")).not.toBeNull();
  });

  it("unarchives at once, a refusal told above the list", async () => {
    unarchiveAccount.mockResolvedValue({ error: { key: "error.AccountNotFound" } });
    show(true);
    choose("unarchive", "old");
    await waitFor(() => expect($('[role="alert"]')?.textContent).toBe("error.AccountNotFound"));
    expect(unarchiveAccount).toHaveBeenCalledWith("old");
    expect(onAccountClick).not.toHaveBeenCalled();
  });
});
