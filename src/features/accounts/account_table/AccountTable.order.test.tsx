import { act, fireEvent, render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, AccountSummary } from "@/bindings";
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

const NAMES = ["Bank", "Broker", "Savings"];
const summaries = NAMES.map(
  (name): AccountSummary => ({
    id: name,
    name,
    currency: "EUR",
    wrapper: null,
    holder: "Ana",
    total_global_value: 0,
    total_unrealized_pnl: null,
    ytd_performance_pct: null,
    archived: false,
    outdated_price_count: 0,
    created_by: null,
  }),
);
const accounts = NAMES.map(
  (id): Account => ({
    id,
    name: id,
    bank_name: "",
    currency: "EUR",
    management_fees_enabled: false,
    profile_id: "mine",
  }),
);

const onAccountClick = vi.fn();
const row = (id: string) => document.getElementById(`account-row-${id}`) as HTMLElement;
const handle = (id: string) => document.getElementById(`account-handle-${id}`);
const listed = () =>
  Array.from(document.querySelectorAll("[data-drag-id]")).map((one) =>
    one.getAttribute("data-drag-id"),
  );

const HEIGHT = 40;
/** Each row where a window would draw it, one under the other. */
function drawn() {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (
    this: HTMLElement,
  ) {
    const top = listed().indexOf(this.dataset.dragId ?? "") * HEIGHT;
    return { top, bottom: top + HEIGHT, left: 0, right: 500 } as DOMRect;
  });
}

async function shown(searchTerm = "") {
  render(
    <AccountTable
      searchTerm={searchTerm}
      showArchived={false}
      onAccountClick={onAccountClick}
      onHoldingOpen={vi.fn()}
    />,
  );
  await waitFor(() => expect(row("Bank")).not.toBeNull());
}

/** Presses the handle of an account and brings the pointer to `y`. */
function drag(id: string, y: number) {
  fireEvent.pointerDown(handle(id) as HTMLElement, { button: 0, clientX: 10, clientY: 20 });
  fireEvent.pointerMove(window, { clientX: 12, clientY: y });
}

describe("AccountTable — the user's order (ACC-007)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    drawn();
    useAppStore.setState({ accounts });
    gateway.subscribeToEvents.mockResolvedValue(() => {});
    gateway.getWrapperLists.mockResolvedValue({ status: "error", error: { code: "Unknown" } });
    gateway.listProfiles.mockResolvedValue({ status: "error", error: { code: "DatabaseError" } });
    gateway.getAccountSummaries.mockResolvedValue({
      status: "ok",
      data: { summaries, holders: ["Ana"], total: null, outdated_prices: [] },
    });
  });
  afterEach(() => {
    vi.restoreAllMocks();
    useAppStore.setState(useAppStore.getInitialState());
  });

  it("moves an account dragged by its handle, and opens none", async () => {
    await shown();
    drag("Bank", 110);
    expect(document.getElementById("account-dragged")?.textContent).toContain("Bank");
    fireEvent.pointerUp(window, { clientX: 12, clientY: 110 });
    fireEvent.click(row("Bank"));
    expect(listed()).toEqual(["Broker", "Savings", "Bank"]);
    expect(document.getElementById("account-dragged")).toBeNull();
    expect(onAccountClick).not.toHaveBeenCalled();
  });

  it.each([
    ["Escape", 12, () => fireEvent.keyDown(window, { key: "Escape" })],
    ["a drop outside the list", 900, () => {}],
  ])("changes nothing on %s", async (_, clientX, cancel) => {
    await shown();
    drag("Bank", 110);
    cancel();
    fireEvent.pointerUp(window, { clientX, clientY: 110 });
    fireEvent.click(row("Bank"));
    expect(listed()).toEqual(NAMES);
    expect(document.getElementById("account-dragged")).toBeNull();
    expect(onAccountClick).not.toHaveBeenCalled();
  });

  it("moves the selected row by one place with Alt and an arrow, and keeps it selected", async () => {
    await shown();
    act(() => row("Savings").focus());
    fireEvent.keyDown(row("Savings"), { key: "ArrowUp", altKey: true });
    expect(listed()).toEqual(["Bank", "Savings", "Broker"]);
    expect(document.activeElement).toBe(row("Savings"));
    fireEvent.keyDown(row("Savings"), { key: "ArrowUp", altKey: true });
    fireEvent.keyDown(row("Savings"), { key: "ArrowUp", altKey: true });
    expect(listed()).toEqual(["Savings", "Bank", "Broker"]);
    fireEvent.keyDown(row("Savings"), { key: "ArrowDown", altKey: true });
    expect(listed()).toEqual(["Bank", "Savings", "Broker"]);
    fireEvent.keyDown(row("Savings"), { key: "ArrowDown" });
    expect(listed()).toEqual(["Bank", "Savings", "Broker"]);
  });

  it("moves nothing while a search filters the list", async () => {
    await shown("b");
    expect(handle("Bank")).toBeNull();
    fireEvent.keyDown(row("Broker"), { key: "ArrowUp", altKey: true });
    expect(listed()).toEqual(["Bank", "Broker"]);
  });

  it("moves nothing while a holder filters the list", async () => {
    await shown();
    fireEvent.click(document.getElementById("account-holder-filter-1") as HTMLElement);
    await waitFor(() => expect(handle("Bank")).toBeNull());
  });

  it("moves nothing in the demo", async () => {
    useAppStore.setState({ demo: { available: true, open: true } });
    await shown();
    expect(handle("Bank")).toBeNull();
  });

  it("shows no handle until the profile of the accounts is known", async () => {
    useAppStore.setState({ accounts: [] });
    await shown();
    expect(handle("Bank")).toBeNull();
    act(() => useAppStore.setState({ accounts }));
    expect(handle("Bank")).not.toBeNull();
  });

  it("sorts by no heading", async () => {
    await shown();
    for (const heading of document.querySelectorAll("th")) {
      expect(heading.hasAttribute("tabindex")).toBe(false);
      expect(heading.hasAttribute("aria-sort")).toBe(false);
      fireEvent.click(heading);
    }
    expect(listed()).toEqual(NAMES);
  });
});
