import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const mockNavigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => mockNavigate }));
vi.mock("@/lib/logger", () => ({ logger: { info: vi.fn(), error: vi.fn() } }));
const mockNavigateWithModal = vi.hoisted(() => vi.fn());
vi.mock("@/lib/modalSearch", () => ({ navigateWithModal: mockNavigateWithModal }));

const fetchFirstSteps = vi.fn().mockResolvedValue(undefined);
const hideFirstSteps = vi.fn();
let mockState: Record<string, unknown> = {};
vi.mock("@/lib/store", () => ({
  openAccounts: (accounts: { archived?: boolean }[]) => accounts.filter((a) => !a.archived),
  selectDemoOpen: (state: { demo: { open: boolean } }) => state.demo.open,
  useAppStore: (select: (state: Record<string, unknown>) => unknown) => select(mockState),
}));

const { useFirstStepsPage } = await import("./useFirstStepsPage");

const steps = { account: true, holdings: false, prices: false, backup: false };

describe("useFirstStepsPage (FST-010, #1030)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockState = {
      firstSteps: steps,
      accounts: [{ id: "acc-1" }, { id: "acc-2" }],
      demo: { open: false, available: false },
      fetchFirstSteps,
      hideFirstSteps,
    };
  });

  // FST-020 — read again on each visit; the count follows what the core reports.
  it("reads the steps again on each visit and counts them", () => {
    const { result } = renderHook(() => useFirstStepsPage());
    expect(fetchFirstSteps).toHaveBeenCalledTimes(1);
    expect(result.current.progress).toEqual({ done: 1, total: 4 });
    expect(result.current.readOnly).toBe(false);
  });

  // A step opens the screen that already does it, and creates nothing by itself.
  it.each([
    ["create-account", "/accounts", { modal: "add-account" }],
    ["opening-balance", "/accounts/acc-1", { modal: "opening-balance" }],
    ["available-cash", "/accounts/acc-1", { modal: "available-cash" }],
    ["import", "/accounts/acc-1", { modal: "account-import" }],
    ["by-hand", "/first-steps", { modal: "add-transaction", prefillAccountId: "acc-1" }],
    ["agent", "/first-steps", { modal: "settings", settingsSection: "agents" }],
    ["price-source", "/first-steps", { modal: "settings", settingsSection: "prices" }],
    ["backup", "/first-steps", { modal: "settings", settingsSection: "your_data" }],
  ] as const)("%s opens its screen", (action, to, params) => {
    const { result } = renderHook(() => useFirstStepsPage());
    act(() => result.current.open(action));
    expect(mockNavigateWithModal).toHaveBeenCalledWith(mockNavigate, to, params);
  });

  // ACC-061 — no form offers an archived account.
  it("puts the holdings in the first account that is not archived", () => {
    mockState.accounts = [{ id: "old", archived: true }, { id: "acc-2" }];
    const { result } = renderHook(() => useFirstStepsPage());
    act(() => result.current.open("import"));
    expect(mockNavigateWithModal).toHaveBeenCalledWith(mockNavigate, "/accounts/acc-2", {
      modal: "account-import",
    });
  });

  // Without an account, the holdings have nowhere to go: nothing opens.
  it("opens no holdings screen without an account", () => {
    mockState.accounts = [];
    const { result } = renderHook(() => useFirstStepsPage());
    act(() => result.current.open("opening-balance"));
    act(() => result.current.open("available-cash"));
    act(() => result.current.open("import"));
    act(() => result.current.open("by-hand"));
    expect(mockNavigateWithModal).not.toHaveBeenCalled();
  });

  // "Hide from the menu" takes the entry out and opens the accounts.
  it("hides the entry and opens the accounts", () => {
    const { result } = renderHook(() => useFirstStepsPage());
    act(() => result.current.hide());
    expect(hideFirstSteps).toHaveBeenCalledTimes(1);
    expect(mockNavigate).toHaveBeenCalledWith({ to: "/accounts" });
  });

  // DEM-020 — in the demo the steps show read-only.
  it("is read-only while the demo is open", () => {
    mockState.demo = { open: true, available: true };
    const { result } = renderHook(() => useFirstStepsPage());
    expect(result.current.readOnly).toBe(true);
  });
});
