import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { Account, AccountSummary } from "@/bindings";
import { useAppStore } from "@/lib/store";
import { useAccountOrder } from "./useAccountOrder";

const summary = (name: string, archived = false): AccountSummary => ({
  id: name,
  name,
  currency: "EUR",
  wrapper: null,
  holder: null,
  total_global_value: 0,
  total_unrealized_pnl: null,
  ytd_performance_pct: null,
  archived,
  outdated_price_count: 0,
  created_by: null,
});

/** The catalog the profile of the accounts is read from. */
function catalog(names: string[], profile_id = "mine") {
  const accounts = names.map(
    (id): Account => ({
      id,
      name: id,
      bank_name: "",
      currency: "EUR",
      management_fees_enabled: false,
      profile_id,
    }),
  );
  useAppStore.setState({ accounts });
}

/** The list of a window just opened on these accounts. */
function opened(...accounts: (string | AccountSummary)[]) {
  const summaries = accounts.map((one) => (typeof one === "string" ? summary(one) : one));
  catalog(summaries.map(({ id }) => id));
  const { result } = renderHook(() => useAccountOrder(summaries));
  return {
    names: () => result.current.ordered.map(({ name }) => name),
    /** Puts an account just under another of those shown, or first. */
    move: (id: string, above: string | null) => {
      const shown = result.current.ordered.filter((one) => !one.archived).map((one) => one.id);
      act(() => result.current.move(id, above, shown));
    },
  };
}

describe("useAccountOrder", () => {
  beforeEach(() => {
    localStorage.clear();
  });
  afterEach(() => {
    useAppStore.setState(useAppStore.getInitialState());
  });

  // ACC-007 — by name, the case ignored and an accented letter with its plain one: the order
  // the price movement report takes in the core (PMV-033, `price_movement_tests.rs`).
  it("lists the accounts by name, case and accents ignored, until one is moved", () => {
    const list = opened("Zeta", "Épargne", "savings", "Factory", "epargne", "Depot");
    expect(list.names()).toEqual(["Depot", "epargne", "Épargne", "Factory", "savings", "Zeta"]);
  });

  it("ACC-S19 — keeps the user's order at the next start, a new account last", () => {
    const list = opened("Bank", "Broker", "Savings");
    list.move("Savings", null);
    expect(list.names()).toEqual(["Savings", "Bank", "Broker"]);
    const later = opened("Alpha", "Bank", "Broker", "Savings");
    expect(later.names()).toEqual(["Savings", "Bank", "Broker", "Alpha"]);
  });

  it("ACC-S20 — leaves the others in their order when accounts go", () => {
    const list = opened("Bank", "Broker", "Joint", "Savings");
    list.move("Savings", null);
    list.move("Bank", "Broker");
    expect(list.names()).toEqual(["Savings", "Broker", "Bank", "Joint"]);
    expect(opened("Joint", "Savings").names()).toEqual(["Savings", "Joint"]);
  });

  it("ACC-S21 — moves past an archived account that is not shown", () => {
    const list = opened("Bank", "Broker", "Savings");
    list.move("Savings", null);
    list.move("Broker", "Savings");
    expect(list.names()).toEqual(["Savings", "Broker", "Bank"]);
    const archived = opened("Bank", summary("Broker", true), "Savings");
    archived.move("Savings", "Bank");
    expect(archived.names()).toEqual(["Broker", "Bank", "Savings"]);
  });

  // ACC-007C — moved up, right before the account shown it was put above.
  it("moves up right before the account it is put above, a hidden one left where it is", () => {
    const list = opened("A", summary("B", true), "C", "D");
    list.move("D", "A");
    expect(list.names()).toEqual(["A", "B", "D", "C"]);
  });

  it("ACC-S22 — lists by name on a computer that holds no order", () => {
    opened("Bank", "Broker", "Savings").move("Savings", null);
    localStorage.clear();
    expect(opened("Bank", "Broker", "Savings").names()).toEqual(["Bank", "Broker", "Savings"]);
  });

  it("keeps the order while the catalog does not hold a new account yet", () => {
    opened("Bank", "Broker").move("Broker", null);
    const summaries = ["Alpha", "Bank", "Broker"].map((name) => summary(name));
    const { result } = renderHook(() => useAccountOrder(summaries));
    expect(result.current.ordered.map(({ name }) => name)).toEqual(["Broker", "Bank", "Alpha"]);
  });

  it("keeps one order for each profile", () => {
    opened("Bank", "Broker").move("Broker", null);
    const summaries = [summary("Bank"), summary("Broker")];
    catalog(["Bank", "Broker"], "parent");
    const { result } = renderHook(() => useAccountOrder(summaries));
    expect(result.current.ordered.map(({ name }) => name)).toEqual(["Bank", "Broker"]);
  });

  it("holds no order for an account dropped where it was", () => {
    opened("Bank", "Broker").move("Broker", "Bank");
    expect(localStorage).toHaveLength(0);
  });
});
