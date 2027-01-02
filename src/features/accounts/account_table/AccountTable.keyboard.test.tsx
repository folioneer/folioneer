import { act, render, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, AccountSummary } from "@/bindings";
import "@/i18n/config";
import { useAppStore } from "@/lib/store";

const { gateway } = vi.hoisted(() => ({
  gateway: {
    getAccountSummaries: vi.fn(),
    subscribeToEvents: vi.fn(),
    listProfiles: vi.fn(),
    getWrapperLists: vi.fn(),
    getAccountDeletionSummary: vi.fn(),
    unarchiveAccount: vi.fn(),
  },
}));
vi.mock("../gateway", () => ({ accountGateway: gateway }));

const { AccountTable } = await import("./AccountTable");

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
const account: Account = {
  id: "open",
  name: "Account open",
  bank_name: "",
  currency: "EUR",
  management_fees_enabled: false,
  country: null,
  wrapper: null,
  cost_basis_method: "WeightedAverage",
  profile_id: "p",
  holder: null,
};

const onAccountClick = vi.fn();
const shown = (id: string) => document.getElementById(id);

async function press(id: string, key: string) {
  render(
    <AccountTable showArchived={true} onAccountClick={onAccountClick} onHoldingOpen={vi.fn()} />,
  );
  await waitFor(() => expect(shown(id)).not.toBeNull());
  act(() => shown(id)?.focus());
  expect(document.activeElement?.id).toBe(id);
  await userEvent.keyboard(key);
}

/** Opens the row's list of other actions by the keyboard, then presses `key` on one. */
async function pressInList(action: string, id: string, key: string) {
  await press(`action-menu-account-${id}`, key);
  act(() => shown(`action-${action}-account-${id}`)?.focus());
  await userEvent.keyboard(key);
}
const KEYS = ["{Enter}", " "];

describe("AccountTable — the keyboard (ACC-010)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState({ accounts: [account] });
    gateway.subscribeToEvents.mockResolvedValue(() => {});
    gateway.getAccountSummaries.mockResolvedValue({
      status: "ok",
      data: {
        summaries: [summary("open", false), summary("old", true)],
        total: null,
        holders: [],
        outdated_prices: [],
      },
    });
    gateway.listProfiles.mockResolvedValue({
      status: "ok",
      data: { profiles: [], in_use: "default" },
    });
    gateway.getWrapperLists.mockReturnValue(new Promise(() => {}));
    gateway.getAccountDeletionSummary.mockReturnValue(new Promise(() => {}));
    gateway.unarchiveAccount.mockReturnValue(new Promise(() => {}));
  });
  afterEach(() => useAppStore.setState(useAppStore.getInitialState()));

  it.each(KEYS)("opens the account from its row with '%s'", async (key) => {
    await press("account-row-open", key);
    expect(onAccountClick).toHaveBeenCalledExactlyOnceWith("open");
  });

  it.each(KEYS)("edits from the button with '%s', without opening the account", async (key) => {
    await press("action-edit-account-open", key);
    expect(shown("edit-account-form")).not.toBeNull();
    expect(onAccountClick).not.toHaveBeenCalled();
  });

  // #1634 (the validated mock) — named in words, as every action of the list.
  it("names the list of the other actions", async () => {
    await press("action-menu-account-open", "{Enter}");
    expect(shown("action-menu-account-open")).toHaveAccessibleName("Other actions");
    expect(shown("action-menu-account-open-list")).toHaveTextContent("ArchiveDelete");
  });

  it.each(KEYS)("asks to archive from the list with '%s' alone", async (key) => {
    await pressInList("archive", "open", key);
    expect(shown("confirm-archive-account-dialog")).not.toBeNull();
    expect(onAccountClick).not.toHaveBeenCalled();
  });

  it.each(KEYS)("unarchives from the list with '%s' alone", async (key) => {
    await pressInList("unarchive", "old", key);
    expect(gateway.unarchiveAccount).toHaveBeenCalledExactlyOnceWith("old");
    expect(onAccountClick).not.toHaveBeenCalled();
  });

  it.each(KEYS)("asks to delete from the list with '%s' alone", async (key) => {
    await pressInList("delete", "open", key);
    expect(gateway.getAccountDeletionSummary).toHaveBeenCalledExactlyOnceWith("open");
    expect(onAccountClick).not.toHaveBeenCalled();
  });
});
