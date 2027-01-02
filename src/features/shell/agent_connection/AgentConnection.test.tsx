import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useAppStore } from "@/lib/store";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, string>) =>
      vars ? `${key}(${Object.values(vars).join(",")})` : key,
    i18n: { language: "fr" },
  }),
  Trans: ({ i18nKey, values }: { i18nKey: string; values: Record<string, string> }) =>
    `${i18nKey}(${Object.values(values).join(",")})`,
}));

const hook = vi.fn();
vi.mock("./useAgentConnections", () => ({ useAgentConnections: () => hook() }));
const profileList = vi.fn();
vi.mock("../useProfileList", () => ({ useProfileList: () => profileList() }));
const one = {
  profiles: [
    { profile: { id: "default-profile", name: null }, account_count: 2, removable: false },
  ],
  in_use: "default-profile",
};
const several = {
  profiles: [
    ...one.profiles,
    { profile: { id: "p-1", name: "Mother" }, account_count: 1, removable: false },
  ],
  in_use: "p-1",
};
profileList.mockReturnValue({ list: one, error: null });

import { AgentConnectionMount } from "./AgentConnectionMount";
import { AgentIndicator } from "./AgentIndicator";
import { ALLOW_AFTER_MS } from "./useActiveAfterAMoment";

const answer = vi.fn();
const answerRemoval = vi.fn();
const answerChange = vi.fn();
const answerReplacement = vi.fn();
const answerArchiving = vi.fn();
const disconnect = vi.fn();
const removeRecordings = vi.fn();
const state = (overrides = {}) => ({
  request: null,
  sessions: [],
  removal: null,
  change: null,
  replacement: null,
  archiving: null,
  user: "phil",
  answer,
  answerRemoval,
  answerChange,
  answerReplacement,
  answerArchiving,
  disconnect,
  removeRecordings,
  ...overrides,
});
const session = (overrides = {}) => ({
  id: 1,
  client: "Claude Code",
  calls: 39,
  started_at: "2026-10-09T14:32:00",
  reads: 27,
  recordings: 12,
  last_recording: { kind: "Purchase", asset: "CW8", date: "2019-12-31" },
  accounts_added: 0,
  last_account: null,
  assets_added: 0,
  last_asset: null,
  ...overrides,
});
const request = { id: 4, client: "Claude Code", asked_at: "2026-10-09T14:32:00" };
const removal = (overrides = {}) => ({
  id: 9,
  session: 1,
  client: "Claude Code",
  asked_at: "2026-10-14T09:00:00",
  transaction: {
    id: "tx-1",
    date: "2026-01-02",
    account: "PEA Boursorama",
    currency: "EUR",
    kind: "OpeningBalance",
    asset_name: "Amundi MSCI World",
    asset_reference: "CW8",
    quantity: "118",
    received_currency: null,
    amount: 31_204_000_000,
    unit_price: 264_440_000,
    fees: 0,
    exchange_rate: 1_000_000,
    note: null,
  },
  ...overrides,
});

const archiving = (overrides = {}) => ({
  id: 17,
  session: 1,
  client: "Claude Code",
  asked_at: "2026-12-23T09:00:00",
  archive: true,
  account: { name: "Old Broker", bank: "Example Bank", latest_transaction: "2019-11-14" },
  ...overrides,
});

const shown = (
  kind: string,
  account: string,
  amount: number,
  holding_moved: string | null,
  cash_moved: number,
) => ({
  transaction: {
    ...removal().transaction,
    id: `tx-${kind}`,
    date: "2026-10-21",
    account,
    kind,
    asset_name: holding_moved === null ? null : "Bitcoin",
    asset_reference: holding_moved === null ? null : "BTC",
    quantity: holding_moved === null ? String(amount / 1_000_000) : "0.5",
    amount,
  },
  holding_moved,
  cash_moved,
});
const replacement = (overrides = {}) => ({
  id: 13,
  session: 1,
  client: "Claude Code",
  asked_at: "2026-10-24T09:00:00",
  transactions: [
    shown("Sell", "Exchange", 21_000_000_000, "-0.5", 21_000_000_000),
    shown("Withdrawal", "Exchange", 21_000_000_000, null, -21_000_000_000),
    shown("Deposit", "Hardware wallet", 21_000_000_000, null, 21_000_000_000),
    shown("Purchase", "Hardware wallet", 21_000_000_000, "0.5", -21_000_000_000),
  ],
  transfer: {
    kind: "Transfer",
    from_account: "Exchange",
    to_account: "Hardware wallet",
    date: "2026-10-21",
    asset_name: "Bitcoin",
    asset_reference: "BTC",
    quantity_sent: "0.5",
    quantity_received: "0.5",
    quantity_not_received: null,
    cost: 21_000_000_000,
    from_currency: "EUR",
    exchange_rate: null,
    converted_cost: null,
    to_currency: "EUR",
  },
  ...overrides,
});

describe("AgentConnectionMount", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    profileList.mockReturnValue({ list: one, error: null });
    vi.useFakeTimers();
  });
  afterEach(() => vi.useRealTimers());

  it("shows nothing while no agent asks", () => {
    hook.mockReturnValue(state());
    const { container } = render(<AgentConnectionMount />);
    expect(container).toBeEmptyDOMElement();
  });

  // DEM-032A — a request waiting when the demo opens is asked once the demo is left.
  it("DEM-032A: keeps the request off the demo, then asks", () => {
    const before = useAppStore.getState().demo;
    hook.mockReturnValue(state({ request }));
    useAppStore.setState({ demo: { ...before, open: true } });
    render(<AgentConnectionMount />);
    expect(screen.queryByRole("dialog")).toBeNull();

    act(() => useAppStore.setState({ demo: before }));
    expect(screen.getByRole("dialog")).toHaveAttribute("id", "agent-connection-dialog");
  });

  // AGT-032 / #770 mock — the dialog names the agent, who started it and when, and says
  // what a yes covers; refusing is the action in focus.
  it("names the agent and what a yes covers, with refusing in focus", () => {
    hook.mockReturnValue(state({ request }));
    render(<AgentConnectionMount />);

    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveAttribute("id", "agent-connection-dialog");
    expect(dialog).toHaveTextContent("Claude Code");
    expect(dialog).toHaveTextContent("agent.connection_started_by_user(phil)");
    expect(dialog).toHaveTextContent("14:32");
    // AGT-100 — with one profile, the paragraph names it and leaves the others out.
    expect(document.getElementById("agent-connection-covers")).toHaveTextContent(
      "agent.connection_reach(profile.default_name) agent.connection_asks",
    );
    expect(document.getElementById("agent-connection-refuse")).toHaveFocus();
  });

  // AGT-100 / AGT-101 — with several profiles, the paragraph names the one in use and says
  // the others are out of reach; profiles that cannot be read, it names none and says why.
  it("names the profile in use, and with several says the others are out of reach", () => {
    hook.mockReturnValue(state({ request }));
    profileList.mockReturnValue({ list: several, error: null });
    const { unmount } = render(<AgentConnectionMount />);
    expect(document.getElementById("agent-connection-covers")).toHaveTextContent(
      "agent.connection_reach(Mother) agent.connection_other_profiles agent.connection_asks",
    );
    unmount();
    profileList.mockReturnValue({ list: null, error: { key: "error.DatabaseError" } });
    render(<AgentConnectionMount />);
    expect(document.getElementById("agent-connection-covers")).toHaveTextContent(
      "agent.connection_reach_unread agent.connection_asks",
    );
    // F27 — profiles that could not be read say so.
    expect(document.getElementById("agent-connection-profiles-error")).toHaveTextContent(
      "error.DatabaseError",
    );
  });

  // #770 mock — the dialog closes only by an answer: no corner button, and each action sends
  // its answer for this request.
  it("closes only by an answer", () => {
    hook.mockReturnValue(state({ request, user: null }));
    render(<AgentConnectionMount />);

    expect(document.getElementById("agent-connection-dialog-close")).toBeNull();
    expect(screen.getByRole("dialog")).toHaveTextContent("agent.connection_started_by_unknown");

    fireEvent.click(screen.getByText("agent.connection_refuse"));
    expect(answer).toHaveBeenLastCalledWith(4, false);
    act(() => vi.advanceTimersByTime(ALLOW_AFTER_MS));
    fireEvent.click(screen.getByText("agent.connection_allow"));
    expect(answer).toHaveBeenLastCalledWith(4, true);
  });

  // #770 mock — neither the corner nor the backdrop dismisses the dialog.
  it("is not dismissed by its backdrop", () => {
    hook.mockReturnValue(state({ request }));
    render(<AgentConnectionMount />);
    const backdrop = screen.getByRole("dialog").parentElement?.querySelector("button[aria-hidden]");
    expect(backdrop).not.toBeNull();

    fireEvent.click(backdrop as HTMLElement);
    expect(answer).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toHaveAttribute("id", "agent-connection-dialog");
  });

  // #770 mock — hard to approve blindly: a dialog that just appeared allows nothing, also
  // when it replaces another one under the pointer.
  it("keeps Allow inactive for a moment after it appears, for each request anew", () => {
    hook.mockReturnValue(state({ request }));
    const { rerender } = render(<AgentConnectionMount />);
    const allow = () => document.getElementById("agent-connection-allow") as HTMLButtonElement;

    expect(allow()).toBeDisabled();
    fireEvent.click(allow());
    expect(answer).not.toHaveBeenCalled();
    act(() => vi.advanceTimersByTime(ALLOW_AFTER_MS));
    expect(allow()).toBeEnabled();

    hook.mockReturnValue(state({ request: { ...request, id: 5, client: "Other" } }));
    rerender(<AgentConnectionMount />);
    expect(allow()).toBeDisabled();
    expect(document.getElementById("agent-connection-refuse")).toHaveFocus();
  });

  // #770 mock — the keyboard stays on the dialog's actions: Tab never reaches what lies
  // behind it.
  it("keeps Tab on the dialog's actions", () => {
    hook.mockReturnValue(state({ request }));
    render(
      <>
        <button type="button" id="behind">
          behind
        </button>
        <AgentConnectionMount />
      </>,
    );
    const refuse = document.getElementById("agent-connection-refuse") as HTMLElement;
    const allow = document.getElementById("agent-connection-allow") as HTMLElement;

    fireEvent.keyDown(document.activeElement as Element, { key: "Tab" });
    expect(refuse).toHaveFocus();

    act(() => vi.advanceTimersByTime(ALLOW_AFTER_MS));
    fireEvent.keyDown(refuse, { key: "Tab" });
    expect(allow).toHaveFocus();
    fireEvent.keyDown(allow, { key: "Tab" });
    expect(refuse).toHaveFocus();
    fireEvent.keyDown(refuse, { key: "Tab", shiftKey: true });
    expect(allow).toHaveFocus();
    expect(document.getElementById("behind")).not.toHaveFocus();
  });
  // AGT-083 — an agent asks to remove a transaction the owner typed: the transaction in
  // full, what would become of it, and that the answer covers it alone; refusing is in
  // focus, and removing is inactive for a moment.
  it("shows a removal request in full, with refusing in focus", () => {
    hook.mockReturnValue(state({ removal: removal() }));
    render(<AgentConnectionMount />);

    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveAttribute("id", "agent-removal-dialog");
    expect(dialog).toHaveTextContent("agent.removal_title(Claude Code)");
    expect(dialog).toHaveTextContent("02/01/2026");
    expect(dialog).toHaveTextContent("PEA Boursorama");
    expect(dialog).toHaveTextContent("transaction.type_openingbalance");
    expect(dialog).toHaveTextContent("Amundi MSCI World (CW8)");
    expect(dialog).toHaveTextContent("118");
    expect(dialog).toHaveTextContent("EUR");
    expect(dialog).toHaveTextContent("agent.removal_becomes_removed");
    expect(dialog).toHaveTextContent("agent.removal_covers");
    expect(document.getElementById("agent-removal-dialog-close")).toBeNull();
    expect(document.getElementById("agent-removal-refuse")).toHaveFocus();
    const remove = document.getElementById("agent-removal-remove") as HTMLButtonElement;
    expect(remove).toBeDisabled();

    fireEvent.click(screen.getByText("agent.removal_refuse"));
    expect(answerRemoval).toHaveBeenLastCalledWith(9, false);
    act(() => vi.advanceTimersByTime(ALLOW_AFTER_MS));
    fireEvent.click(remove);
    expect(answerRemoval).toHaveBeenLastCalledWith(9, true);
  });

  // AGT-111 — an agent asks to archive an account: its name, its bank and its latest
  // transaction, what would become of it; refusing is in focus, and archiving is inactive for
  // a moment.
  it("shows an archiving request, with refusing in focus", () => {
    hook.mockReturnValue(state({ archiving: archiving() }));
    render(<AgentConnectionMount />);

    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveAttribute("id", "agent-archiving-dialog");
    expect(dialog).toHaveTextContent("agent.archiving_title_archive(Claude Code)");
    expect(dialog).toHaveTextContent("Old Broker");
    expect(dialog).toHaveTextContent("Example Bank");
    expect(dialog).toHaveTextContent("14/11/2019");
    expect(dialog).toHaveTextContent("agent.archiving_becomes_archived");
    expect(dialog).toHaveTextContent("agent.archiving_covers");
    expect(document.getElementById("agent-archiving-dialog-close")).toBeNull();
    expect(document.getElementById("agent-archiving-refuse")).toHaveFocus();
    const accept = document.getElementById("agent-archiving-accept") as HTMLButtonElement;
    expect(accept).toBeDisabled();

    fireEvent.click(screen.getByText("agent.archiving_refuse"));
    expect(answerArchiving).toHaveBeenLastCalledWith(17, false);
    act(() => vi.advanceTimersByTime(ALLOW_AFTER_MS));
    fireEvent.click(accept);
    expect(answerArchiving).toHaveBeenLastCalledWith(17, true);
  });

  // AGT-111 — a request to unarchive says so; an account with no bank and no transaction has
  // neither row.
  it("shows an unarchiving request, without the rows the account has nothing for", () => {
    const account = { name: "Old Broker", bank: null, latest_transaction: null };
    hook.mockReturnValue(state({ archiving: archiving({ archive: false, account }) }));
    render(<AgentConnectionMount />);

    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveTextContent("agent.archiving_title_unarchive(Claude Code)");
    expect(dialog).toHaveTextContent("agent.archiving_becomes_unarchived");
    expect(dialog).toHaveTextContent("agent.archiving_unarchive");
    expect(dialog).not.toHaveTextContent("agent.archiving_bank");
    expect(dialog).not.toHaveTextContent("agent.archiving_latest_transaction");
  });

  // AGT-083 — a transaction on the account's cash has no asset and no quantity to show.
  it("shows no asset for a transaction on the account's cash", () => {
    const cash = removal().transaction;
    hook.mockReturnValue(
      state({
        removal: removal({
          transaction: { ...cash, kind: "Deposit", asset_name: null, asset_reference: null },
        }),
      }),
    );
    render(<AgentConnectionMount />);

    const dialog = screen.getByRole("dialog");
    expect(dialog).not.toHaveTextContent("agent.transaction_asset");
    expect(dialog).not.toHaveTextContent("agent.transaction_quantity");
    expect(dialog).toHaveTextContent("agent.transaction_amount");
  });

  // AGT-089 — an agent asks to change a transaction the owner typed: it as it is and as it
  // would become, the values that change marked in both; refusing is in focus, and changing
  // is inactive for a moment.
  it("shows a change request as it is and as it would become, with refusing in focus", () => {
    const asItIs = removal().transaction;
    hook.mockReturnValue(
      state({
        change: {
          ...removal(),
          id: 11,
          becomes: { ...asItIs, quantity: "100", amount: 26_400_000_000 },
          moved: ["quantity", "amount"],
        },
      }),
    );
    render(<AgentConnectionMount />);

    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveAttribute("id", "agent-change-dialog");
    expect(dialog).toHaveTextContent("agent.change_title(Claude Code)");
    expect(dialog).toHaveTextContent("agent.change_as_it_is");
    expect(dialog).toHaveTextContent("agent.change_as_it_becomes");
    expect(document.getElementById("agent-change-was-quantity")).toHaveTextContent("118");
    expect(document.getElementById("agent-change-was-quantity")).toHaveClass("line-through");
    expect(document.getElementById("agent-change-becomes-quantity")).toHaveTextContent("100");
    expect(document.getElementById("agent-change-becomes-quantity")).toHaveClass("text-m3-primary");
    expect(document.getElementById("agent-change-was-account")).not.toHaveClass("line-through");
    expect(dialog).toHaveTextContent("agent.change_becomes_changed");
    expect(dialog).toHaveTextContent("agent.change_covers");
    expect(document.getElementById("agent-change-dialog-close")).toBeNull();
    expect(document.getElementById("agent-change-refuse")).toHaveFocus();
    const change = document.getElementById("agent-change-change") as HTMLButtonElement;
    expect(change).toBeDisabled();

    fireEvent.click(screen.getByText("agent.removal_refuse"));
    expect(answerChange).toHaveBeenLastCalledWith(11, false);
    act(() => vi.advanceTimersByTime(ALLOW_AFTER_MS));
    fireEvent.click(change);
    expect(answerChange).toHaveBeenLastCalledWith(11, true);
  });

  it("num_s6 shows both quantities whole when an agent changes one satoshi", () => {
    const asItIs = { ...removal().transaction, quantity: "0.01234567" };
    const becomes = { ...asItIs, quantity: "0.01234568" };
    hook.mockReturnValue(
      state({
        change: { ...removal({ transaction: asItIs }), id: 11, becomes, moved: ["quantity"] },
      }),
    );
    render(<AgentConnectionMount />);
    const was = document.getElementById("agent-change-was-quantity");
    expect(was).toHaveTextContent(/^0[.,]01234567$/);
    const becoming = document.getElementById("agent-change-becomes-quantity");
    expect(becoming).toHaveTextContent(/^0[.,]01234568$/);
  });

  // AGT-089 — a change the removal rows would not show, a note, has a row of its own; the
  // unit price, fees and rate that do not move show none.
  it("shows a row for a note the change moves, and none for what stays", () => {
    const asItIs = removal().transaction;
    hook.mockReturnValue(
      state({
        change: {
          ...removal(),
          id: 12,
          becomes: { ...asItIs, note: "PEA transfer" },
          moved: ["note"],
        },
      }),
    );
    render(<AgentConnectionMount />);

    expect(document.getElementById("agent-change-becomes-note")).toHaveTextContent("PEA transfer");
    expect(document.getElementById("agent-change-becomes-note")).toHaveClass("text-m3-primary");
    expect(document.getElementById("agent-change-was-fees")).toBeNull();
    expect(document.getElementById("agent-change-was-unit_price")).toBeNull();
  });

  // AGT-083 — the keyboard stays on the removal dialog's actions, and its backdrop does not
  // dismiss it.
  it("keeps Tab on the removal dialog's actions and ignores its backdrop", () => {
    hook.mockReturnValue(state({ removal: removal() }));
    render(
      <>
        <button type="button" id="behind">
          behind
        </button>
        <AgentConnectionMount />
      </>,
    );
    const refuse = document.getElementById("agent-removal-refuse") as HTMLElement;
    const remove = document.getElementById("agent-removal-remove") as HTMLElement;
    act(() => vi.advanceTimersByTime(ALLOW_AFTER_MS));
    fireEvent.keyDown(refuse, { key: "Tab" });
    expect(remove).toHaveFocus();
    fireEvent.keyDown(remove, { key: "Tab" });
    expect(refuse).toHaveFocus();
    expect(document.getElementById("behind")).not.toHaveFocus();

    const backdrop = screen.getByRole("dialog").parentElement?.querySelector("button[aria-hidden]");
    fireEvent.click(backdrop as HTMLElement);
    expect(answerRemoval).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toHaveAttribute("id", "agent-removal-dialog");
  });

  // AGT-083 — a split's quantity is its factor, and a total of 0 is shown as 0.
  it("shows a split's factor and a total of 0", () => {
    const split = { ...removal().transaction, kind: "Split", quantity: "2", amount: 0 };
    hook.mockReturnValue(state({ removal: removal({ transaction: split }) }));
    render(<AgentConnectionMount />);

    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveTextContent("transaction.type_split");
    expect(within(dialog).getByText("2")).toBeInTheDocument();
    expect(within(dialog).getByText(/^0[.,]00 EUR$/)).toBeInTheDocument();
  });

  // AGT-083 — a dividend or a return of capital shows the amount received in its currency,
  // with every decimal it carries, and what the account was credited when the two differ.
  it.each(["Dividend", "ReturnOfCapital"])("shows the amount received of a %s", (kind) => {
    const abroad = {
      ...removal().transaction,
      kind,
      quantity: "50.125",
      received_currency: "USD",
      amount: 46_110_000,
    };
    hook.mockReturnValue(state({ removal: removal({ transaction: abroad }) }));
    const { rerender } = render(<AgentConnectionMount />);
    const labels = () =>
      [...screen.getByRole("dialog").querySelectorAll("dt")].map((dt) => dt.textContent);
    const value = (label: string) => screen.getByText(label).nextElementSibling;

    expect(value("agent.transaction_received")).toHaveTextContent(/^50[.,]125 USD$/);
    expect(value("agent.transaction_credited")).toHaveTextContent(/^46[.,]11 EUR$/);
    expect(labels()).not.toContain("agent.transaction_quantity");
    expect(labels()).not.toContain("agent.transaction_amount");

    const converted = { ...abroad, quantity: "50", received_currency: "EUR", amount: 50_000_000 };
    hook.mockReturnValue(state({ removal: removal({ transaction: converted }) }));
    rerender(<AgentConnectionMount />);
    expect(value("agent.transaction_received")).toHaveTextContent(/^50[.,]00 EUR$/);
    expect(labels()).not.toContain("agent.transaction_credited");
  });

  // AGT-083 / AGT-089 — a change shows what the account was credited on both sides when the
  // currencies differ on either.
  it("shows both credits when a change brings the amount to the account's currency", () => {
    const asItIs = {
      ...removal().transaction,
      kind: "ReturnOfCapital",
      quantity: "45",
      received_currency: "USD",
      amount: 41_400_000,
    };
    const becomes = { ...asItIs, received_currency: "EUR", amount: 45_000_000 };
    const change = {
      ...removal({ transaction: asItIs }),
      id: 14,
      becomes,
      moved: ["currency", "amount"],
    };
    hook.mockReturnValue(state({ change }));
    render(<AgentConnectionMount />);

    const cell = (id: string) => document.getElementById(`agent-change-${id}`);
    expect(cell("was-quantity")).toHaveTextContent(/^45[.,]00 USD$/);
    expect(cell("becomes-quantity")).toHaveTextContent(/^45[.,]00 EUR$/);
    // AGT-088 — the currency alone moved: it is the amount received that is marked.
    expect(cell("becomes-quantity")?.className).toBe(cell("becomes-amount")?.className);
    expect(cell("becomes-quantity")?.className).not.toBe(cell("becomes-date")?.className);
    expect(cell("was-amount")).toHaveTextContent(/^41[.,]40 EUR$/);
    expect(cell("becomes-amount")).toHaveTextContent(/^45[.,]00 EUR$/);
  });

  // AGT-092 — an agent asks to replace four transactions with a transfer: the four struck
  // through, each with its signs and "Cash" on the cash, the transfer in the accent colour,
  // what becomes of it; refusing is in focus, and replacing is inactive for a moment.
  it("shows a replacement request, the four struck through above the transfer", () => {
    hook.mockReturnValue(state({ replacement: replacement() }));
    render(<AgentConnectionMount />);

    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveAttribute("id", "agent-replacement-dialog");
    expect(dialog).toHaveTextContent("agent.replacement_title(Claude Code)");
    expect(dialog).toHaveTextContent("agent.replacement_removed");
    expect(
      within(dialog).getByRole("columnheader", { name: "agent.transaction_amount" }),
    ).toBeInTheDocument();
    const sale = document.getElementById("agent-replacement-removed-sell") as HTMLElement;
    expect(sale).toHaveClass("line-through");
    expect(sale).toHaveTextContent("Exchange");
    expect(sale).toHaveTextContent("21/10/2026");
    expect(sale).toHaveTextContent("transaction.type_sell");
    expect(sale).toHaveTextContent("Bitcoin");
    expect(sale).toHaveTextContent(/\u22120[.,]5/);
    expect(sale).toHaveTextContent(/\+21[\s\u202f,.]?000[.,]00 EUR/);
    const withdrawal = document.getElementById("agent-replacement-removed-withdrawal");
    expect(withdrawal).toHaveTextContent("agent.replacement_cash");
    expect(withdrawal).toHaveTextContent(/\u221221[\s\u202f,.]?000[.,]00 EUR/);
    expect(document.getElementById("agent-replacement-removed-deposit")).toHaveTextContent(
      /\+21[\s\u202f,.]?000[.,]00 EUR/,
    );
    const purchase = document.getElementById("agent-replacement-removed-purchase");
    expect(purchase).toHaveTextContent(/\+0[.,]5/);
    expect(purchase).toHaveTextContent(/\u221221[\s\u202f,.]?000[.,]00 EUR/);

    expect(dialog).toHaveTextContent("agent.replacement_recorded");
    expect(document.getElementById("agent-replacement-transfer-from")).toHaveTextContent(
      "Exchange",
    );
    expect(document.getElementById("agent-replacement-transfer-to")).toHaveTextContent(
      "Hardware wallet",
    );
    expect(document.getElementById("agent-replacement-transfer-asset")).toHaveTextContent(
      "Bitcoin (BTC)",
    );
    expect(document.getElementById("agent-replacement-transfer-quantity")).toHaveTextContent(
      /agent\.replacement_quantity\(0[.,]5,0[.,]5\)/,
    );
    const cost = document.getElementById("agent-replacement-transfer-cost") as HTMLElement;
    expect(cost).toHaveClass("text-m3-primary");
    expect(cost).toHaveTextContent(/^21[\s\u202f,.]?000[.,]00 EUR$/);
    expect(dialog).toHaveTextContent("agent.replacement_becomes(Bitcoin,Hardware wallet)");
    expect(document.getElementById("agent-replacement-fee-in-kind")).toBeNull();
    expect(dialog).toHaveTextContent("agent.replacement_covers");
    expect(document.getElementById("agent-replacement-dialog-close")).toBeNull();
    expect(document.getElementById("agent-replacement-refuse")).toHaveFocus();
    const replace = document.getElementById("agent-replacement-replace") as HTMLButtonElement;
    expect(replace).toBeDisabled();

    fireEvent.click(screen.getByText("agent.removal_refuse"));
    expect(answerReplacement).toHaveBeenLastCalledWith(13, false);
    act(() => vi.advanceTimersByTime(ALLOW_AFTER_MS));
    fireEvent.click(replace);
    expect(answerReplacement).toHaveBeenLastCalledWith(13, true);
  });

  // AGT-092 — between currencies the cost moved names the rate and the converted cost; less
  // received than sent adds the fee in kind.
  it("shows the rate between currencies and the fee in kind", () => {
    const transfer = {
      ...replacement().transfer,
      quantity_received: "0.4",
      quantity_not_received: "0.1",
      exchange_rate: 1_080_000,
      converted_cost: 22_680_000_000,
      to_currency: "USD",
    };
    hook.mockReturnValue(state({ replacement: replacement({ transfer }) }));
    render(<AgentConnectionMount />);

    expect(document.getElementById("agent-replacement-transfer-cost")).toHaveTextContent(
      /agent\.replacement_cost_converted\(21[\s\u202f,.]?000[.,]00 EUR,22[\s\u202f,.]?680[.,]00 USD,1[.,]08\)/,
    );
    expect(document.getElementById("agent-replacement-fee-in-kind")).toHaveTextContent(
      /agent\.replacement_fee_in_kind\(0[.,]1,Exchange\)/,
    );
  });

  // AGT-096 / #1072 mock — a withdrawal and a deposit become a cash transfer: the two struck
  // through, then from, to, the deposit's date and the amount; no asset, quantity, cost or fee
  // in kind.
  it("shows a withdrawal and a deposit replaced with a cash transfer", () => {
    const cash = replacement({
      transactions: [
        shown("Withdrawal", "Bank", 2_000_000_000, null, -2_000_000_000),
        shown("Deposit", "PEA", 2_000_000_000, null, 2_000_000_000),
      ],
      transfer: {
        kind: "CashTransfer",
        from_account: "Bank",
        to_account: "PEA",
        date: "2026-03-04",
        amount_sent: 2_000_000_000,
        from_currency: "EUR",
        amount_received: null,
        exchange_rate: null,
        to_currency: "EUR",
      },
    });
    hook.mockReturnValue(state({ replacement: cash }));
    render(<AgentConnectionMount />);

    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveTextContent("agent.replacement_cash_title(Claude Code)");
    expect(dialog).toHaveTextContent("agent.replacement_cash_removed");
    expect(document.getElementById("agent-replacement-removed-withdrawal")).toHaveTextContent(
      /−2[\s\u202f,.]?000[.,]00 EUR/,
    );
    expect(document.getElementById("agent-replacement-removed-deposit")).toHaveTextContent(
      /\+2[\s\u202f,.]?000[.,]00 EUR/,
    );
    expect(document.getElementById("agent-replacement-transfer-from")).toHaveTextContent("Bank");
    expect(document.getElementById("agent-replacement-transfer-to")).toHaveTextContent("PEA");
    expect(document.getElementById("agent-replacement-transfer-date")).toHaveTextContent(
      /04.03.2026|03.04.2026|2026.03.04/,
    );
    expect(document.getElementById("agent-replacement-transfer-amount")).toHaveTextContent(
      /^2[\s\u202f,.]?000[.,]00 EUR$/,
    );
    for (const key of ["asset", "quantity", "cost"]) {
      expect(document.getElementById(`agent-replacement-transfer-${key}`)).toBeNull();
    }
    expect(document.getElementById("agent-replacement-fee-in-kind")).toBeNull();
    expect(dialog).toHaveTextContent("agent.replacement_cash_becomes");
    expect(dialog).toHaveTextContent("agent.replacement_cash_covers");
    expect(document.getElementById("agent-replacement-refuse")).toHaveFocus();
  });

  // AGT-096 — between currencies the amount names what arrived and the rate the two imply.
  it("shows a cash transfer between currencies at the rate implied", () => {
    const cash = replacement({
      transactions: [
        shown("Withdrawal", "Bank", 1_000_000_000, null, -1_000_000_000),
        shown("Deposit", "US Broker", 1_075_000_000, null, 1_075_000_000),
      ],
      transfer: {
        kind: "CashTransfer",
        from_account: "Bank",
        to_account: "US Broker",
        date: "2026-05-11",
        amount_sent: 1_000_000_000,
        from_currency: "EUR",
        amount_received: 1_075_000_000,
        exchange_rate: 1_075_000,
        to_currency: "USD",
      },
    });
    hook.mockReturnValue(state({ replacement: cash }));
    render(<AgentConnectionMount />);

    expect(document.getElementById("agent-replacement-transfer-amount")).toHaveTextContent(
      /agent\.replacement_cost_converted\(1[\s\u202f,.]?000[.,]00 EUR,1[\s\u202f,.]?075[.,]00 USD,1[.,]075\)/,
    );
  });

  // AGT-083 — an agent asking to connect comes first; the removal waits its turn.
  it("shows a connection request before a removal request", () => {
    hook.mockReturnValue(state({ request, removal: null }));
    render(<AgentConnectionMount />);
    expect(screen.getByRole("dialog")).toHaveAttribute("id", "agent-connection-dialog");
  });
});

describe("AgentIndicator", () => {
  beforeEach(() => vi.clearAllMocks());

  it("shows nothing while no agent is connected", () => {
    hook.mockReturnValue(state());
    const { container } = render(<AgentIndicator />);
    expect(container).toBeEmptyDOMElement();
  });

  // AGT-033 / AGT-034 — the header names each connected agent and disconnects the one asked.
  it("names each connected agent and disconnects the one asked", () => {
    hook.mockReturnValue(
      state({
        sessions: [session(), session({ id: 2, client: "Claude Desktop" })],
      }),
    );
    render(<AgentIndicator />);

    expect(document.getElementById("agent-connected-1")).toHaveTextContent(
      "agent.connected(Claude Code)",
    );
    expect(document.getElementById("agent-connected-2")).toHaveTextContent(
      "agent.connected(Claude Desktop)",
    );

    expect(document.getElementById("agent-connected-2")).toHaveAttribute("title", "Claude Desktop");
    const second = document.getElementById("agent-disconnect-2") as HTMLElement;
    expect(second).toHaveAccessibleName("agent.disconnect_client(Claude Desktop)");

    fireEvent.click(second);
    expect(disconnect).toHaveBeenCalledWith(2);
  });

  // AGT-052 — the header's agent opens what its session did: since when, how much it
  // read and recorded, and its last recording.
  it("opens what the session did from the agent's name", () => {
    hook.mockReturnValue(state({ sessions: [session()] }));
    render(<AgentIndicator />);
    expect(screen.queryByRole("dialog")).toBeNull();
    const opener = document.getElementById("agent-connected-1") as HTMLElement;
    expect(opener).toHaveAccessibleName("agent.session_open(Claude Code)");

    fireEvent.click(opener);

    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveAttribute("id", "agent-session-dialog");
    expect(dialog).toHaveTextContent("agent.connected(Claude Code)");
    expect(dialog).toHaveTextContent("14:32");
    expect(dialog).toHaveTextContent("agent.session_read_count(27)");
    expect(dialog).toHaveTextContent("agent.session_recorded_count(12)");
    expect(dialog).toHaveTextContent("transaction.type_purchase · CW8 · 31/12/2019");
    expect(document.getElementById("agent-session-note")).toHaveTextContent(
      "agent.session_remove_note(12)",
    );

    fireEvent.click(document.getElementById("agent-session-close") as HTMLElement);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  // AGT-064 — the session dialog says how many assets the session added and names the
  // last one, between what it read and what it recorded; none is said as such.
  it("says the assets the session added, or that it added none", () => {
    hook.mockReturnValue(
      state({
        sessions: [
          session({ assets_added: 2, last_asset: { name: "Air Liquide", reference: "AI" } }),
        ],
      }),
    );
    const { unmount } = render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);
    const rows = () =>
      Array.from(screen.getByRole("dialog").querySelectorAll("dt")).map((row) => [
        row.textContent,
        row.nextElementSibling?.textContent,
      ]);
    expect(rows()[1]).toEqual(["agent.session_read", "agent.session_read_count(27)"]);
    expect(rows()[3]).toEqual([
      "agent.session_assets",
      "agent.session_assets_count(2,Air Liquide,AI)",
    ]);
    expect(rows()[4]).toEqual(["agent.session_recorded", "agent.session_recorded_count(12)"]);
    unmount();

    hook.mockReturnValue(state({ sessions: [session()] }));
    render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);
    expect(rows()[3]).toEqual(["agent.session_assets", "agent.session_none"]);
  });

  // AGT-054 / AGT-068 — the session dialog says how many accounts the session created and
  // names the last one, above the assets it added; none is said as such.
  it("says the accounts the session created, or that it created none", () => {
    hook.mockReturnValue(
      state({ sessions: [session({ accounts_added: 1, last_account: "Hardware wallet" })] }),
    );
    const { unmount } = render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);
    const rows = () =>
      Array.from(screen.getByRole("dialog").querySelectorAll("dt")).map((row) => [
        row.textContent,
        row.nextElementSibling?.textContent,
      ]);
    expect(rows()[2]).toEqual([
      "agent.session_accounts",
      "agent.session_accounts_count(1,Hardware wallet)",
    ]);
    expect(rows()[3]?.[0]).toBe("agent.session_assets");
    unmount();

    hook.mockReturnValue(state({ sessions: [session()] }));
    render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);
    expect(rows()[2]).toEqual(["agent.session_accounts", "agent.session_none"]);
  });

  // AGT-053 — removing everything asks to confirm, keeping is the action in focus, and
  // only the confirmation removes.
  it("removes everything the session recorded only after a confirmation that keeps by default", () => {
    hook.mockReturnValue(state({ sessions: [session()] }));
    render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);

    fireEvent.click(document.getElementById("agent-session-remove") as HTMLElement);
    const confirmation = screen.getByRole("dialog");
    expect(confirmation).toHaveAttribute("id", "agent-session-remove-dialog");
    expect(confirmation).toHaveTextContent("agent.session_confirm_title(Claude Code)");
    expect(confirmation).toHaveTextContent("agent.session_confirm_message(12)");
    expect(document.getElementById("agent-session-remove-keep")).toHaveFocus();

    fireEvent.click(document.getElementById("agent-session-remove-keep") as HTMLElement);
    expect(removeRecordings).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toHaveAttribute("id", "agent-session-dialog");

    fireEvent.click(document.getElementById("agent-session-remove") as HTMLElement);
    fireEvent.click(document.getElementById("agent-session-remove-confirm") as HTMLElement);
    expect(removeRecordings).toHaveBeenCalledWith(1);
    expect(screen.getByRole("dialog")).toHaveAttribute("id", "agent-session-dialog");
  });

  // AGT-053 — a session with nothing left to remove offers no removal.
  it("offers no removal when the session has no recording left", () => {
    hook.mockReturnValue(state({ sessions: [session({ recordings: 0, last_recording: null })] }));
    render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);

    expect(document.getElementById("agent-session-remove")).toBeDisabled();
    expect(document.getElementById("agent-session-note")).toHaveTextContent(
      "agent.session_nothing",
    );
    expect(screen.getByRole("dialog")).toHaveTextContent("agent.session_none");
  });

  // AGT-032 / AGT-054 — an agent that asks to connect comes first: the session dialog gives
  // way until the request is answered.
  it("gives way to a connection request and comes back once it is answered", () => {
    hook.mockReturnValue(state({ sessions: [session()] }));
    const { rerender } = render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);
    expect(document.getElementById("agent-session-dialog")).not.toBeNull();

    hook.mockReturnValue(state({ sessions: [session()], request }));
    rerender(<AgentIndicator />);
    expect(document.getElementById("agent-session-dialog")).toBeNull();

    hook.mockReturnValue(state({ sessions: [session()] }));
    rerender(<AgentIndicator />);
    expect(document.getElementById("agent-session-dialog")).not.toBeNull();
  });

  // AGT-083 / AGT-054 — an agent that asks to remove a transaction comes first too.
  it("gives way to a removal request and comes back once it is answered", () => {
    hook.mockReturnValue(state({ sessions: [session()] }));
    const { rerender } = render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);

    hook.mockReturnValue(state({ sessions: [session()], removal: removal() }));
    rerender(<AgentIndicator />);
    expect(document.getElementById("agent-session-dialog")).toBeNull();

    hook.mockReturnValue(state({ sessions: [session()] }));
    rerender(<AgentIndicator />);
    expect(document.getElementById("agent-session-dialog")).not.toBeNull();
  });

  // AGT-089 / AGT-054 — an agent that asks to change a transaction comes first as well.
  it("gives way to a change request and comes back once it is answered", () => {
    hook.mockReturnValue(state({ sessions: [session()] }));
    const { rerender } = render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);

    const asItIs = removal().transaction;
    hook.mockReturnValue(
      state({
        sessions: [session()],
        change: { ...removal(), becomes: { ...asItIs, quantity: "0.000001" }, moved: ["quantity"] },
      }),
    );
    rerender(<AgentIndicator />);
    expect(document.getElementById("agent-session-dialog")).toBeNull();

    hook.mockReturnValue(state({ sessions: [session()] }));
    rerender(<AgentIndicator />);
    expect(document.getElementById("agent-session-dialog")).not.toBeNull();
  });

  // AGT-092 — the session dialog gives way to a replacement request as to the others.
  it("gives way to a replacement request and comes back once it is answered", () => {
    hook.mockReturnValue(state({ sessions: [session()] }));
    const { rerender } = render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);

    hook.mockReturnValue(state({ sessions: [session()], replacement: replacement() }));
    rerender(<AgentIndicator />);
    expect(document.getElementById("agent-session-dialog")).toBeNull();

    hook.mockReturnValue(state({ sessions: [session()] }));
    rerender(<AgentIndicator />);
    expect(document.getElementById("agent-session-dialog")).not.toBeNull();
  });

  // AGT-111 — the session dialog gives way to an archiving request as to the others.
  it("gives way to an archiving request and comes back once it is answered", () => {
    hook.mockReturnValue(state({ sessions: [session()] }));
    const { rerender } = render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);

    hook.mockReturnValue(state({ sessions: [session()], archiving: archiving() }));
    rerender(<AgentIndicator />);
    expect(document.getElementById("agent-session-dialog")).toBeNull();

    hook.mockReturnValue(state({ sessions: [session()] }));
    rerender(<AgentIndicator />);
    expect(document.getElementById("agent-session-dialog")).not.toBeNull();
  });

  // AGT-054 — a connection request that arrives while the removal asks to confirm takes
  // the place of both dialogs until it is answered.
  it("gives way to a connection request while the removal asks to confirm", () => {
    hook.mockReturnValue(state({ sessions: [session()] }));
    const { rerender } = render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);
    fireEvent.click(document.getElementById("agent-session-remove") as HTMLElement);
    expect(document.getElementById("agent-session-remove-confirm")).not.toBeNull();

    hook.mockReturnValue(state({ sessions: [session()], request }));
    rerender(<AgentIndicator />);
    expect(document.getElementById("agent-session-remove-confirm")).toBeNull();
    expect(document.getElementById("agent-session-dialog")).toBeNull();
  });

  // AGT-054 — the removal's confirmation closes, with the session dialog, when the session
  // ends.
  it("closes the removal's confirmation when the session ends", () => {
    const other = session({ id: 2, client: "Claude Desktop" });
    hook.mockReturnValue(state({ sessions: [session(), other] }));
    const { rerender } = render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);
    fireEvent.click(document.getElementById("agent-session-remove") as HTMLElement);
    expect(document.getElementById("agent-session-remove-confirm")).not.toBeNull();

    hook.mockReturnValue(state({ sessions: [other] }));
    rerender(<AgentIndicator />);
    expect(document.getElementById("agent-connected-2")).not.toBeNull();
    expect(document.getElementById("agent-session-remove-confirm")).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  // AGT-034 — the dialog disconnects its agent, and closes once the session is gone.
  it("disconnects from the dialog, which closes with its session", () => {
    hook.mockReturnValue(state({ sessions: [session()] }));
    const { rerender } = render(<AgentIndicator />);
    fireEvent.click(document.getElementById("agent-connected-1") as HTMLElement);

    fireEvent.click(document.getElementById("agent-session-disconnect") as HTMLElement);
    expect(disconnect).toHaveBeenCalledWith(1);

    hook.mockReturnValue(state());
    rerender(<AgentIndicator />);
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
