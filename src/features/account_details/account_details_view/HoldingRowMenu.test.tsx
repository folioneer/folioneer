import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "@/i18n/config";
import { useAppStore } from "@/lib/store";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import { HoldingRow } from "./HoldingRow";

const navigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => navigate }));

const HOLDING = {
  assetId: "ardent",
  assetName: "Ardent Industries",
  assetReference: "ARDT",
  heldQuantity: "2",
  averagePriceMicro: 100_000_000,
  realizedPnlRaw: 0,
  realizedLost: null,
  canEnterPrice: true,
  currentPrice: { kind: "present", formatted: "150.00" },
  staleness: { key: "mkt.staleness_today" },
  sourceLabel: "mkt.source_yahoo",
  priceOutdated: false,
  fetchFailure: null,
  unrecordedSplits: [],
  isCash: false,
} as unknown as HoldingRowViewModel;
const CASH = {
  ...HOLDING,
  assetId: "cash",
  assetName: "Cash EUR",
  isCash: true,
  heldQuantity: "500",
};
const SPLITS = [
  { date: "2022-07-18", new: 20, old: 1 },
  { date: "2024-03-04", new: 1, old: 10 },
];

const ACCOUNTS = [
  { id: "broker", name: "Broker", currency: "EUR" },
  { id: "wallet", name: "Wallet", currency: "USD" },
];
const given = ({ archived = false, accounts = ACCOUNTS } = {}) =>
  useAppStore.setState({ assets: [{ id: "ardent", is_archived: archived }], accounts } as never);

const handlers = () => ({
  onBuy: vi.fn(),
  onSell: vi.fn(),
  onDividend: vi.fn(),
  onTransfer: vi.fn(),
  onPriceHistory: vi.fn(),
  onManageFee: vi.fn(),
  onSplit: vi.fn(),
  onSplitMark: vi.fn(),
  onShareExchange: vi.fn(),
  onFraction: vi.fn(),
  onWriteOff: vi.fn(),
  onLots: vi.fn(),
  onAccountFee: vi.fn(),
  onTransferCash: vi.fn(),
});
type Handlers = ReturnType<typeof handlers>;

/** Shows the row of an account whose handlers are `on`, and gives them back. */
function show(row: HoldingRowViewModel, on: Partial<Handlers> = handlers(), readOnly = false) {
  render(
    <table>
      <tbody>
        <HoldingRow row={row} accountId="broker" {...(on as Handlers)} readOnly={readOnly} />
      </tbody>
    </table>,
  );
  return on as Handlers;
}
const openList = () => fireEvent.click(screen.getByRole("button", { name: "Other actions" }));
const openGroup = () => fireEvent.click(screen.getByRole("menuitem", { name: "Other operations" }));
const names = () => screen.queryAllByRole("menuitem").map((item) => item.textContent);
const choose = (name: string) => fireEvent.click(screen.getByRole("menuitem", { name }));

beforeEach(async () => {
  navigate.mockClear();
  given();
  await i18n.changeLanguage("en");
});

// #1528 — the validated mock: the actions of a row, by their names.
describe("the list of a holding's other actions", () => {
  it("names the usual ones first, the rarer once their group is unfolded", () => {
    show(HOLDING);
    openList();
    const usual = [
      "Record a dividend",
      "Transfer to another account",
      "Asset's price",
      "Management fees",
      "Other operations",
    ];
    expect(names()).toEqual(usual);
    openGroup();
    expect(names()).toEqual([
      ...usual,
      "Split",
      "Exchange shares",
      "Record a fraction sold for cash",
      "Write off",
      "Lots",
    ]);
  });

  it("div_013 records a dividend of this holding, trf_050 transfers it", () => {
    const on = show(HOLDING);
    openList();
    choose("Record a dividend");
    expect(on.onDividend).toHaveBeenCalledWith("ardent");
    expect(names()).toEqual([]);
    openList();
    choose("Transfer to another account");
    const holding = {
      assetId: "ardent",
      assetName: "Ardent Industries",
      assetReference: "ARDT",
      heldQuantity: "2",
      averagePriceMicro: 100_000_000,
    };
    const account = { accountName: "Broker", accountCurrency: "EUR" };
    expect(on.onTransfer).toHaveBeenCalledWith({ ...holding, ...account });
    openList();
    openGroup();
    choose("Exchange shares");
    expect(on.onShareExchange).toHaveBeenCalledWith({ ...holding, ...account });
    openList();
    openGroup();
    choose("Write off");
    expect(on.onWriteOff).toHaveBeenCalledWith(holding);
  });

  it.each([
    ["mkt_070", "Asset's price", "onPriceHistory", ["ardent"]],
    ["fee_011", "Management fees", "onManageFee", ["ardent", "Ardent Industries"]],
    ["spl_061", "Split", "onSplit", ["ardent"]],
    ["fra_010", "Record a fraction sold for cash", "onFraction", ["ardent"]],
    ["#515", "Lots", "onLots", ["ardent"]],
  ] as const)("%s opens « %s » for this holding", (_, name, handler, given) => {
    const on = show(HOLDING);
    openList();
    openGroup();
    choose(name);
    expect(on[handler]).toHaveBeenCalledWith(...given);
  });

  it("keeps for an archived asset its dividend, its prices, its fees and its lots", () => {
    given({ archived: true });
    show(HOLDING);
    openList();
    openGroup();
    expect(names()).toEqual([
      "Record a dividend",
      "Asset's price",
      "Management fees",
      "Other operations",
      "Lots",
    ]);
  });

  it("offers no transfer without another account, nor what the account does not have", () => {
    given({ accounts: ACCOUNTS.slice(0, 1) });
    show(HOLDING, { ...handlers(), onManageFee: undefined, onLots: undefined });
    openList();
    openGroup();
    expect(names()).not.toContain("Transfer to another account");
    expect(names()).not.toContain("Management fees");
    expect(names()).not.toContain("Lots");
  });

  it("is not there where nothing is recorded", () => {
    show({ ...HOLDING, unrecordedSplits: SPLITS }, handlers(), true);
    expect(screen.queryByRole("button", { name: "Other actions" })).toBeNull();
    // The split is still told, on hover.
    expect(screen.getByTitle(/20-for-1 split reported on/)).toHaveTextContent("Split");
  });

  it("does not open the asset behind it on a double click or on Enter", () => {
    show(HOLDING);
    openList();
    fireEvent.doubleClick(screen.getByRole("menuitem", { name: "Other operations" }));
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Enter" });
    expect(navigate).not.toHaveBeenCalled();
  });
});

describe("a split the account has not recorded (MKT-233, MKT-235)", () => {
  const holding = { ...HOLDING, unrecordedSplits: SPLITS };
  const answer = (name: string, description: RegExp) =>
    screen.getByRole("menuitem", { name, description });

  it("is a word on the row, and a sentence with two answers in the list", () => {
    const on = show(holding);
    expect(document.getElementById("holding-unrecorded-split-ardent")).toHaveTextContent("Split");
    openList();
    expect(screen.getAllByRole("group", { name: /split reported on/ })).toHaveLength(2);
    fireEvent.click(answer("Record the split", /^1-for-10 split reported on .*2024/));
    expect(on.onSplit).toHaveBeenCalledWith("ardent", { date: "2024-03-04", new: 1, old: 10 });
    openList();
    fireEvent.click(answer("Mark as handled", /^20-for-1 split reported on .*2022/));
    expect(on.onSplitMark).toHaveBeenCalledWith("ardent", "2022-07-18");
  });

  it("is told without an answer for an archived asset, and not at all when there is none", () => {
    given({ archived: true });
    show(holding);
    openList();
    expect(screen.getByRole("menu")).toHaveTextContent("20-for-1 split reported on");
    expect(names()).not.toContain("Record the split");
    expect(names()).not.toContain("Mark as handled");
  });

  it("leaves the row as it is without one", () => {
    show(HOLDING);
    expect(document.getElementById("holding-unrecorded-split-ardent")).toBeNull();
  });
});

describe("the list of the cash line (CSH-091)", () => {
  it("#1633 is not there while the line is at zero: nothing in it could be done", () => {
    show({ ...CASH, heldQuantity: "0" });
    expect(screen.queryByRole("button", { name: "Other actions" })).toBeNull();
    expect(screen.getByRole("button", { name: "Record deposit" })).toBeEnabled();
  });

  it("records an account fee or a cash transfer", () => {
    const on = show(CASH);
    openList();
    expect(names()).toEqual(["Record account fees", "Transfer cash to another account"]);
    choose("Transfer cash to another account");
    expect(on.onTransferCash).toHaveBeenCalledWith({
      heldCash: "500",
      accountName: "Broker",
      accountCurrency: "EUR",
    });
    openList();
    choose("Record account fees");
    expect(on.onAccountFee).toHaveBeenCalledOnce();
  });

  it("offers no transfer without another account", () => {
    given({ accounts: ACCOUNTS.slice(0, 1) });
    show(CASH);
    openList();
    expect(names()).toEqual(["Record account fees"]);
  });

  it("is not there where nothing is recorded", () => {
    show(CASH, handlers(), true);
    expect(screen.queryByRole("button", { name: "Other actions" })).toBeNull();
  });
});
