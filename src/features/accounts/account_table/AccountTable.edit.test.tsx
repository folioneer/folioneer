import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, AccountSummary } from "@/bindings";
import { useAppStore } from "@/lib/store";

const { gateway } = vi.hoisted(() => ({
  gateway: {
    getAccountSummaries: vi.fn(),
    subscribeToEvents: vi.fn(),
    listProfiles: vi.fn(),
    getWrapperLists: vi.fn(),
    updateAccount: vi.fn(),
    setAccountCostBasisMethod: vi.fn(),
    moveAccountToProfile: vi.fn(),
    setAccountHolder: vi.fn(),
  },
}));
vi.mock("../gateway", () => ({ accountGateway: gateway }));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));
vi.mock("../useWrapperLists", () => ({ useWrapperLists: () => null }));

const { AccountTable } = await import("./AccountTable");

const summary: AccountSummary = {
  id: "a",
  name: "Alpha",
  currency: "EUR",
  wrapper: null,
  holder: "Claire",
  total_global_value: 0,
  total_unrealized_pnl: null,
  ytd_performance_pct: null,
  archived: false,
  outdated_price_count: 0,
  created_by: null,
};
const account: Account = {
  id: "a",
  name: "Alpha",
  bank_name: "Fortuneo",
  currency: "EUR",
  management_fees_enabled: true,
  country: null,
  wrapper: null,
  cost_basis_method: "Fifo",
  profile_id: "p-parent",
  holder: "Claire",
};
const profile = (id: string, name: string | null) => ({
  profile: { id, name },
  account_count: 1,
  removable: false,
});

const field = (name: string) =>
  document.querySelector<HTMLSelectElement>(`#edit-account-form [name="${name}"]`);

async function openTheForm() {
  render(
    <AccountTable
      searchTerm=""
      showArchived={false}
      onAccountClick={vi.fn()}
      onHoldingOpen={vi.fn()}
    />,
  );
  await act(async () => {});
  await act(async () => {
    fireEvent.click(document.getElementById("action-edit-account-a") as HTMLElement);
  });
}

// #1113 — the edit form, opened from the account's row.
describe("AccountTable — the edit form opened from a row", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    gateway.subscribeToEvents.mockResolvedValue(() => {});
    gateway.getAccountSummaries.mockResolvedValue({
      status: "ok",
      data: { summaries: [summary], total: null, holders: [], outdated_prices: [] },
    });
    gateway.listProfiles.mockResolvedValue({
      status: "ok",
      data: {
        profiles: [profile("default", null), profile("p-parent", "Parent")],
        in_use: "default",
      },
    });
    useAppStore.setState({ accounts: [account] });
  });
  afterEach(() => {
    useAppStore.setState({ accounts: [] });
  });

  it("CBM-030 / PFL-031: shows the account's own method and profile", async () => {
    await openTheForm();

    expect(field("cost_basis_method")?.value).toBe("Fifo");
    expect(field("profile_id")?.value).toBe("p-parent");
  });

  it("CBM-030: a FIFO account can be put on the weighted average", async () => {
    gateway.updateAccount.mockResolvedValue({ status: "ok", data: account });
    gateway.setAccountCostBasisMethod.mockResolvedValue({ status: "ok", data: account });
    await openTheForm();

    fireEvent.change(field("cost_basis_method") as HTMLElement, {
      target: { value: "WeightedAverage" },
    });
    await act(async () => {
      fireEvent.submit(document.getElementById("edit-account-form") as HTMLElement);
    });

    expect(gateway.setAccountCostBasisMethod).toHaveBeenCalledWith("a", "WeightedAverage");
    expect(gateway.moveAccountToProfile).not.toHaveBeenCalled();
  });

  it("ACC-017: an account the catalog cannot give is told, its form never opened empty", async () => {
    const fetchAccounts = vi.fn().mockRejectedValue(new Error("boom"));
    useAppStore.setState({ accounts: [], fetchAccounts });
    await openTheForm();

    expect(document.getElementById("edit-account-form")).toBeNull();
    expect(screen.getByRole("alert")).toHaveTextContent("error.Unknown");
  });

  it("ACC-017: an account missing from the catalog is read again before its form opens", async () => {
    const fetchAccounts = vi.fn(async () => useAppStore.setState({ accounts: [account] }));
    useAppStore.setState({ accounts: [], fetchAccounts });
    await openTheForm();

    expect(field("bank_name")?.value).toBe("Fortuneo");
  });
});
