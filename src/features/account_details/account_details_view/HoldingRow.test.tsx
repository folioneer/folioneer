import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Asset } from "@/bindings";
import { useAppStore } from "@/lib/store";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import { HoldingRow } from "./HoldingRow";

const navigateMock = vi.fn();
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => navigateMock,
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
    i18n: { language: "en-US" },
  }),
}));

const baseRow: HoldingRowViewModel = {
  assetId: "asset-1",
  assetName: "Apple Inc",
  assetReference: "AAPL",
  assetCurrency: "USD",
  quantity: "2.000000",
  exactQuantity: null,
  heldQuantity: "2",
  averagePrice: "100.00",
  averagePriceMicro: 100_000_000,
  currentValue: "300.00",
  realizedPnl: "0.00",
  realizedPnlRaw: 0,
  realizedLost: null,
  canEnterPrice: true,
  currentPrice: { kind: "present", formatted: "150.00" },
  currentPriceDate: "2024-01-15",
  unrealizedPnl: "100.00",
  unrealizedPnlRaw: 100_000_000,
  performancePct: "50.00%",
  dividendsReceived: "0.00",
  managementFees: "0.00",
  weightPct: "—",
  feeRatePct: null,
  totalReturnPct: "50.00%",
  totalReturnPctRaw: 50_000_000,
  isCash: false,
  staleness: { key: "mkt.staleness_today" },
  sourceLabel: "mkt.source_yahoo",
  priceOutdated: false,
  unrecordedSplits: [],
  fetchFailure: null,
};

const onDeposit = vi.fn();

const renderInTable = (row: HoldingRowViewModel, readOnly = false) =>
  render(
    <table>
      <tbody>
        <HoldingRow
          row={row}
          accountId="account-1"
          onBuy={vi.fn()}
          onSell={vi.fn()}
          onPriceHistory={vi.fn()}
          onDeposit={onDeposit}
          onWithdraw={vi.fn()}
          readOnly={readOnly}
        />
      </tbody>
    </table>,
  );

describe("HoldingRow — price cell (MKT-030, MKT-140, MKT-142)", () => {
  // NUM-014
  it("gives the exact quantity of a holding shown cut on hover", () => {
    renderInTable({ ...baseRow, quantity: "0.0123…", exactQuantity: "0.01234567" });
    expect(screen.getByTitle("0.01234567")).toHaveTextContent("0.0123…");
  });

  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  it("mkt_140, mkt_142 shows the current price, its source and its age on hover", () => {
    renderInTable(baseRow);
    const price = screen.getByTitle("mkt.source_yahoo · mkt.staleness_today");
    expect(price).toHaveTextContent("150.00");
  });

  // ACD-052 — weight % cell renders after the current value
  it("renders the weight % cell", () => {
    const { container } = renderInTable({ ...baseRow, weightPct: "22,00%" });
    const cell = container.querySelector("#holding-weight-pct-asset-1");
    expect(cell).not.toBeNull();
    expect(cell?.textContent).toBe("22,00%");
  });

  // FEE-074 — the active schedule's rate rides along in the fees cell
  it("renders the fee rate next to the management fees when a schedule exists", () => {
    const { container } = renderInTable({
      ...baseRow,
      managementFees: "12,34",
      feeRatePct: "1,50%",
    });
    const cell = container.querySelector("#holding-management-fees-asset-1");
    expect(cell?.textContent).toContain("12,34");
    expect(container.querySelector("#holding-fee-rate-asset-1")?.textContent).toBe("· 1,50%");
  });

  // FEE-074 — no schedule → the fees cell shows the amount alone
  it("renders no fee rate marker without a schedule", () => {
    const { container } = renderInTable({ ...baseRow, managementFees: "12,34" });
    expect(container.querySelector("#holding-fee-rate-asset-1")).toBeNull();
  });

  // WOF-059 — the lost part of the realized P&L shows under it only when there is one.
  it("shows the lost amount under the realized P&L when there is one", () => {
    const none = renderInTable(baseRow);
    expect(none.container.querySelector("#holding-realized-lost-asset-1")).toBeNull();
    none.unmount();
    const lost = renderInTable({ ...baseRow, realizedLost: "-1 072,50" });
    expect(lost.container.querySelector("#holding-realized-lost-asset-1")?.textContent).toBe(
      "account_details.realized_lost",
    );
  });

  // FEE-076 — the fees cell is absent when the account has the mechanism disabled
  it("omits the management fees cell when showManagementFees is false", () => {
    const { container } = render(
      <table>
        <tbody>
          <HoldingRow
            row={baseRow}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onPriceHistory={vi.fn()}
            showManagementFees={false}
          />
        </tbody>
      </table>,
    );
    expect(container.querySelector("#holding-management-fees-asset-1")).toBeNull();
  });

  it("does not render a standalone 'as of date' sub-line (compact cell)", () => {
    renderInTable(baseRow);
    // The price_as_of key was removed in the compact-cell pass — staleness
    // conveys recency on its own.
    expect(screen.queryByText(/account_details\.price_as_of/)).not.toBeInTheDocument();
    expect(screen.queryByText(/as of 2024-01-15/)).not.toBeInTheDocument();
  });

  it("renders 'Missing ticker' diagnostic when asset_reference is empty (MKT-032)", () => {
    renderInTable({
      ...baseRow,
      currentPrice: { kind: "missing_ticker" },
      staleness: null,
      sourceLabel: null,
    });
    expect(screen.getByText("mkt.price_state.missing_ticker")).toBeInTheDocument();
    // No source or staleness when there's no price
    expect(document.getElementById("holding-price-source-asset-1")).toBeNull();
  });

  it("renders 'No price available' diagnostic when reference present but no price (MKT-032)", () => {
    renderInTable({
      ...baseRow,
      currentPrice: { kind: "no_price_available" },
      staleness: null,
      sourceLabel: null,
    });
    expect(screen.getByText("mkt.price_state.no_price_available")).toBeInTheDocument();
    expect(document.getElementById("holding-price-source-asset-1")).toBeNull();
  });

  it("'Missing ticker' is a clickable button with stable id (MKT-032 / E1)", () => {
    renderInTable({
      ...baseRow,
      assetId: "asset-42",
      currentPrice: { kind: "missing_ticker" },
      staleness: null,
      sourceLabel: null,
    });
    const button = screen.getByRole("button", { name: "mkt.price_state.missing_ticker" });
    expect(button).toBeInTheDocument();
    expect(button.id).toBe("action-edit-missing-ticker-asset-42");
  });

  it("clicking 'Missing ticker' navigates with modal+editAssetId+focusField search params", () => {
    renderInTable({
      ...baseRow,
      assetId: "asset-42",
      currentPrice: { kind: "missing_ticker" },
      staleness: null,
      sourceLabel: null,
    });
    fireEvent.click(screen.getByRole("button", { name: "mkt.price_state.missing_ticker" }));
    expect(navigateMock).toHaveBeenCalledTimes(1);
    const firstCall = navigateMock.mock.calls[0];
    if (!firstCall) throw new Error("expected navigate to be called");
    const arg = firstCall[0] as { search: (prev: object) => object };
    expect(arg.search({})).toEqual({
      modal: "edit-asset",
      editAssetId: "asset-42",
      focusField: "reference",
    });
  });

  it("'No price available' diagnostic stays non-interactive", () => {
    renderInTable({
      ...baseRow,
      currentPrice: { kind: "no_price_available" },
      staleness: null,
      sourceLabel: null,
    });
    expect(screen.queryByRole("button", { name: "mkt.price_state.no_price_available" })).toBeNull();
    expect(screen.queryByRole("link", { name: "mkt.price_state.no_price_available" })).toBeNull();
  });
});

describe("HoldingRow — a price typed by hand (MKT-158)", () => {
  it.each([
    [true, "says so beside the price"],
    [false, "says nothing when it is fetched"],
  ])("typed by hand: %s — %s", (typedByHand) => {
    useAppStore.setState({
      assets: [{ id: "asset-1", price_refresh_blocked: typedByHand } as Asset],
      accounts: [],
    });
    renderInTable(baseRow);
    expect(screen.getByText("150.00")).toBeInTheDocument();
    const mark = document.getElementById("holding-price-typed-by-hand-asset-1");
    expect(mark !== null).toBe(typedByHand);
  });
});

describe("HoldingRow — double-click opens Edit Asset modal", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  it("double-clicking a holding row navigates with modal=edit-asset+editAssetId", () => {
    renderInTable(baseRow);
    const row = screen.getByText("Apple Inc").closest("tr");
    if (!row) throw new Error("expected a holding row");
    fireEvent.doubleClick(row);
    expect(navigateMock).toHaveBeenCalledTimes(1);
    const arg = navigateMock.mock.calls[0]?.[0] as { search: (prev: object) => object };
    expect(arg.search({})).toEqual({ modal: "edit-asset", editAssetId: "asset-1" });
  });

  it("does not open the modal when the asset is archived", () => {
    useAppStore.setState({
      assets: [{ id: "asset-1", is_archived: true, currency: "USD" }] as unknown as Asset[],
      accounts: [],
    });
    renderInTable(baseRow);
    const row = screen.getByText("Apple Inc").closest("tr");
    if (!row) throw new Error("expected a holding row");
    fireEvent.doubleClick(row);
    expect(navigateMock).not.toHaveBeenCalled();
  });

  // SEL-010 / SEL-037 — the Sell action is disabled on an archived asset; the purchase is not.
  it("disables Sell, and not Buy, when the asset is archived", () => {
    useAppStore.setState({
      assets: [{ id: "asset-1", is_archived: true, currency: "USD" }] as unknown as Asset[],
      accounts: [],
    });
    renderInTable(baseRow);
    expect(screen.getByRole("button", { name: "transaction.action_sell" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "transaction.action_buy" })).toBeEnabled();
  });

  it("pressing Enter on a holding row opens the edit-asset modal", () => {
    renderInTable(baseRow);
    const row = screen.getByText("Apple Inc").closest("tr");
    if (!row) throw new Error("expected a holding row");
    fireEvent.keyDown(row, { key: "Enter" });
    expect(navigateMock).toHaveBeenCalledTimes(1);
    const arg = navigateMock.mock.calls[0]?.[0] as { search: (prev: object) => object };
    expect(arg.search({})).toEqual({ modal: "edit-asset", editAssetId: "asset-1" });
  });

  it("Enter bubbling from an inner action button does not open the modal", () => {
    renderInTable(baseRow);
    const buyButton = screen.getByRole("button", { name: "transaction.action_buy" });
    fireEvent.keyDown(buyButton, { key: "Enter" });
    expect(navigateMock).not.toHaveBeenCalled();
  });

  it("keeps an archived row out of the tab order and inert to Enter", () => {
    useAppStore.setState({
      assets: [{ id: "asset-1", is_archived: true, currency: "USD" }] as unknown as Asset[],
      accounts: [],
    });
    renderInTable(baseRow);
    const row = screen.getByText("Apple Inc").closest("tr");
    if (!row) throw new Error("expected a holding row");
    expect(row).not.toHaveAttribute("tabindex");
    fireEvent.keyDown(row, { key: "Enter" });
    expect(navigateMock).not.toHaveBeenCalled();
  });
});

describe("HoldingRow — outdated price (MKT-207)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
  });

  it("marks an outdated price in place of its age, and leaves a current one as it is", () => {
    const { unmount } = renderInTable({ ...baseRow, priceOutdated: true });
    expect(document.getElementById("holding-price-outdated-asset-1")).toHaveTextContent(
      "mkt.outdated.row_label",
    );
    unmount();
    renderInTable({ ...baseRow, priceOutdated: false });
    expect(document.getElementById("holding-price-outdated-asset-1")).toBeNull();
    expect(screen.getByTitle(/mkt.staleness_today$/)).toBeInTheDocument();
  });
});

describe("HoldingRow — dividend columns (DIV-072)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  it("renders the dividends-received amount and the total-return %", () => {
    renderInTable({
      ...baseRow,
      dividendsReceived: "42.50",
      totalReturnPct: "12.75%",
      totalReturnPctRaw: 12_750_000,
    });
    expect(screen.getByText("42.50")).toBeInTheDocument();
    expect(screen.getByText("12.75%")).toBeInTheDocument();
  });

  it("renders an em dash for total return when not computable", () => {
    // weightPct is given a value so total-return is the only dash in the row.
    renderInTable({
      ...baseRow,
      totalReturnPct: "—",
      totalReturnPctRaw: null,
      weightPct: "12,00%",
    });
    // The dividends cell still shows its (zero) amount; total-return is the dash.
    expect(screen.getByText("—")).toBeInTheDocument();
  });

  it("colors a negative total return with the loss style", () => {
    renderInTable({
      ...baseRow,
      totalReturnPct: "-8.25%",
      totalReturnPctRaw: -8_250_000,
    });
    const cell = screen.getByText("-8.25%");
    expect(cell).toBeInTheDocument();
    expect(cell.className).toContain("text-m3-loss");
  });
});

describe("HoldingRow — where nothing is recorded", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  // TODO-006 — the view-transactions button shows the ledger the header's journal
  // button uses, on a holding row and on the cash row alike.
  it.each([
    ["holding", baseRow],
    ["cash", { ...baseRow, assetId: "system-cash-eur", assetReference: "EUR", isCash: true }],
  ])("shows the ledger icon on the %s row's view-transactions button", (_kind, row) => {
    renderInTable(row as HoldingRowViewModel);
    const button = document.querySelector(
      `#action-view-transactions-${(row as HoldingRowViewModel).assetId}`,
    );
    expect(button).toBeInTheDocument();
    expect(button?.getAttribute("aria-label")).toBe("transaction.list_title");
    expect(button?.querySelector("svg.lucide-scroll-text")).toBeInTheDocument();
    expect(button?.querySelector("svg.lucide-search")).toBeNull();
  });

  it("hides Buy/Sell/price-history mutating actions but keeps view-transactions", () => {
    renderInTable(baseRow, true);
    expect(document.querySelector("#action-buy-asset-1")).toBeNull();
    expect(document.querySelector("#action-sell-asset-1")).toBeNull();
    expect(document.querySelector("#action-price-history-asset-1")).toBeNull();
    expect(document.querySelector("#action-view-transactions-asset-1")).toBeInTheDocument();
  });

  it("hides Deposit/Withdraw on the cash row in read-only mode", () => {
    const cashRow: HoldingRowViewModel = {
      ...baseRow,
      assetId: "system-cash-eur",
      assetReference: "EUR",
      isCash: true,
    };
    renderInTable(cashRow, true);
    expect(document.querySelector("#action-record-deposit-system-cash-eur")).toBeNull();
    expect(document.querySelector("#action-record-withdrawal-system-cash-eur")).toBeNull();
    expect(document.querySelector("#action-view-transactions-system-cash-eur")).toBeInTheDocument();
  });

  // #1671 (the validated mock) — with no cash yet, the row says where it is entered.
  it.each([
    ["offers it while the account has none", "0", false, true],
    ["no longer offers it once there is cash", "500", false, false],
    ["does not offer it where nothing is recorded", "0", true, false],
  ])("entering the available cash: %s", (_case, heldQuantity, readOnly, offered) => {
    renderInTable({ ...baseRow, assetId: "system-cash-eur", isCash: true, heldQuantity }, readOnly);
    const action = document.querySelector("#action-enter-available-cash");
    expect(action !== null).toBe(offered);
    if (!action) return;
    fireEvent.click(action);
    expect(onDeposit).toHaveBeenCalledTimes(1);
  });

  it("does not open the Edit Asset modal on double-click in read-only mode", () => {
    renderInTable(baseRow, true);
    const row = screen.getByText("Apple Inc").closest("tr");
    if (!row) throw new Error("expected a holding row");
    fireEvent.doubleClick(row);
    expect(navigateMock).not.toHaveBeenCalled();
  });

  it("hides the missing-ticker edit shortcut (shows plain text) in read-only mode", () => {
    renderInTable(
      {
        ...baseRow,
        currentPrice: { kind: "missing_ticker" },
        staleness: null,
        sourceLabel: null,
      },
      true,
    );
    expect(document.querySelector("#action-edit-missing-ticker-asset-1")).toBeNull();
    // The plain state text still renders, just not as a clickable write affordance.
    expect(screen.getByText("mkt.price_state.missing_ticker")).toBeInTheDocument();
  });

  it("hides the Record-FX-rate shortcut in read-only mode", () => {
    renderInTable(
      {
        ...baseRow,
        assetId: "asset-usd-1",
        assetCurrency: "USD",
        unrealizedPnl: "—",
        unrealizedPnlRaw: null,
        performancePct: "—",
        currentPrice: { kind: "present", formatted: "150.00" },
      },
      true,
    );
    expect(document.getElementById("action-record-fx-rate-asset-usd-1")).toBeNull();
  });
});

// ---------------------------------------------------------------------------
// FXR-012 — foreign-currency "—" cell becomes a clickable shortcut
// FXR-090 — staleness label renders when a converted value is shown
// ---------------------------------------------------------------------------

describe("HoldingRow — FX shortcut on foreign-currency holding (FXR-012)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  const foreignRow: HoldingRowViewModel = {
    ...baseRow,
    assetId: "asset-usd-1",
    assetCurrency: "USD",
    // unrealizedPnl "—" signals no usable rate (FXR-034/091)
    unrealizedPnl: "—",
    unrealizedPnlRaw: null,
    performancePct: "—",
    currentPrice: { kind: "present", formatted: "150.00" },
  };

  it("renders the FX shortcut button on a foreign-currency holding row (FXR-012)", () => {
    renderInTable(foreignRow);
    expect(document.getElementById("action-record-fx-rate-asset-usd-1")).toBeInTheDocument();
  });

  it("clicking the FX shortcut navigates with modal=record-fx-rate plus fxFrom/fxTo (FXR-012)", () => {
    useAppStore.setState({
      assets: [
        { id: "asset-usd-1", currency: "USD", is_archived: false },
      ] as unknown as import("@/bindings").Asset[],
      accounts: [{ id: "account-1", currency: "EUR" }] as unknown as import("@/bindings").Account[],
    });

    renderInTable({ ...foreignRow, accountId: "account-1" } as HoldingRowViewModel & {
      accountId: string;
    });
    fireEvent.click(document.getElementById("action-record-fx-rate-asset-usd-1") as HTMLElement);

    expect(navigateMock).toHaveBeenCalledTimes(1);
    const arg = navigateMock.mock.calls[0]?.[0] as { search: (prev: object) => object };
    expect(arg.search({})).toEqual({
      modal: "record-fx-rate",
      fxFrom: "USD",
      fxTo: "EUR",
    });
  });
});

describe("HoldingRow — FX rate staleness label (FXR-090)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  it("renders the FX staleness label when a converted value is shown (FXR-090)", () => {
    renderInTable({
      ...baseRow,
      fxStaleness: { key: "currency.rate_staleness_today" },
    } as HoldingRowViewModel & { fxStaleness: unknown });
    expect(screen.getByText("currency.rate_staleness_today")).toBeInTheDocument();
  });

  it("does not render FX staleness when no converted value (FXR-090)", () => {
    renderInTable({
      ...baseRow,
      fxStaleness: null,
    } as HoldingRowViewModel & { fxStaleness: unknown });
    expect(screen.queryByText(/currency\.rate_staleness/)).not.toBeInTheDocument();
  });
});

// #1600 — a line mixes two currencies when the asset's is not the account's.
describe("HoldingRow — a figure in another currency than the account's", () => {
  const unhinted = { ...baseRow, sourceLabel: null, staleness: null };
  const figures = () =>
    ["current-price", "current-value", "avg-price", "dividends-received"].map(
      (figure) => document.querySelector(`#holding-${figure}-asset-1`)?.textContent,
    );
  const inAccount = (currency: string) =>
    useAppStore.setState({ accounts: [{ id: "account-1", name: "Broker", currency }] } as never);

  it("#1600 shows the currency of the price and of the value, and of them alone", () => {
    inAccount("EUR");
    renderInTable(unhinted);
    expect(figures()).toEqual(["150.00 USD", "300.00 USD", "100.00", "0.00"]);
  });

  it("#1600 shows none in an account in the same currency", () => {
    inAccount("USD");
    renderInTable(unhinted);
    expect(figures()).toEqual(["150.00", "300.00", "100.00", "0.00"]);
  });

  it("#1600 shows none beside a figure there is not", () => {
    inAccount("EUR");
    renderInTable({
      ...unhinted,
      currentPrice: { kind: "no_price_available" },
      currentValue: "—",
    });
    expect(figures().slice(0, 2)).toEqual(["mkt.price_state.no_price_available", "—"]);
  });
});

// MKT-143, PRF-S13 — with no price, the value is the cost: the line says so.
describe("HoldingRow — a holding nobody priced", () => {
  const value = () => document.querySelector("#holding-current-value-asset-1")?.textContent;
  beforeEach(() => {
    useAppStore.setState({
      accounts: [{ id: "account-1", name: "Broker", currency: "USD" }],
    } as never);
  });

  it("#1601 says that the value of a holding with no price is its cost", () => {
    renderInTable({
      ...baseRow,
      currentPrice: { kind: "no_price_available" },
      currentValue: "1,000.00",
    });
    expect(value()).toBe("1,000.00 account_details.at_cost");
  });

  it("#1601 says nothing beside a value that comes from a price, nor beside no value", () => {
    renderInTable(baseRow);
    expect(value()).toBe("300.00");
    cleanup();
    renderInTable({
      ...baseRow,
      currentPrice: { kind: "no_price_available" },
      currentValue: "—",
    });
    expect(value()).toBe("—");
  });
});

describe("HoldingRow — cash row (CSH-110 view transactions)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  const cashRow: HoldingRowViewModel = {
    ...baseRow,
    assetId: "system-cash-eur",
    assetName: "Cash EUR",
    assetReference: "EUR",
    isCash: true,
    heldQuantity: "500",
  };

  it("renders a View-transactions inspect action on the cash row (CSH-110)", () => {
    render(
      <table>
        <tbody>
          <HoldingRow
            row={cashRow}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onPriceHistory={vi.fn()}
            onDeposit={vi.fn()}
            onWithdraw={vi.fn()}
          />
        </tbody>
      </table>,
    );
    expect(document.querySelector("#action-view-transactions-system-cash-eur")).toBeInTheDocument();
  });

  it("navigates to the cash asset's transaction list when inspect is clicked (CSH-110)", () => {
    render(
      <table>
        <tbody>
          <HoldingRow
            row={cashRow}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onPriceHistory={vi.fn()}
            onDeposit={vi.fn()}
            onWithdraw={vi.fn()}
          />
        </tbody>
      </table>,
    );
    fireEvent.click(document.querySelector("#action-view-transactions-system-cash-eur")!);
    expect(navigateMock).toHaveBeenCalledTimes(1);
    const arg = navigateMock.mock.calls[0]?.[0] as { params: { assetId: string } };
    expect(arg.params.assetId).toBe("system-cash-eur");
  });
});

describe("HoldingRow — management fees column + action (FEE-052/011)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  const renderWithManageFee = (
    row: HoldingRowViewModel,
    onManageFee: (assetId: string, assetName: string) => void,
    readOnly = false,
  ) =>
    render(
      <table>
        <tbody>
          <HoldingRow
            row={row}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onPriceHistory={vi.fn()}
            onManageFee={onManageFee}
            readOnly={readOnly}
          />
        </tbody>
      </table>,
    );

  it("renders the management fees cell value (FEE-052)", () => {
    renderWithManageFee({ ...baseRow, managementFees: "12.34" }, vi.fn());
    const cell = document.querySelector("#holding-management-fees-asset-1");
    expect(cell).toHaveTextContent("12.34");
  });
});

describe("HoldingRow — performance since the start (MKT-035, ACD-059)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
  });

  it.each([
    ["a gain", "42.00%", 42_000_000, "text-m3-gain"],
    ["a loss", "-3.00%", -3_000_000, "text-m3-loss"],
    ["an absent figure", "—", null, "text-m3-on-surface-variant"],
  ])("colours %s", (_, performancePct, unrealizedPnlRaw, colour) => {
    renderInTable({ ...baseRow, performancePct, unrealizedPnlRaw });
    const figure = document.querySelector("#holding-performance-asset-1 span");
    expect(figure).toHaveTextContent(performancePct);
    expect(figure).toHaveClass(colour);
  });
});

describe("HoldingRow — its first cells", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
  });

  // TODO-005 — the actions come first on the asset line, before the asset name,
  // their buttons on one line (#1528).
  it("TODO-005 puts the asset line's actions in the first cell, before the asset, on one line", () => {
    renderInTable(baseRow);
    const actionsCell = document.querySelector("tr > td:first-child");
    const assetCell = document.querySelector("tr > td:nth-child(2)");
    expect(actionsCell?.querySelector("#action-buy-asset-1")).toBeInTheDocument();
    expect(actionsCell?.querySelector("#action-view-transactions-asset-1")).toBeInTheDocument();
    expect(assetCell).toHaveTextContent("Apple Inc");
    expect(actionsCell?.firstElementChild).toHaveClass("flex");
  });

  // TODO-005 — the cash line follows the same order: deposit, withdrawal and history first.
  it("TODO-005 puts the cash line's actions in the first cell, before the asset, on one line", () => {
    renderInTable({ ...baseRow, isCash: true, assetName: "Cash", assetReference: "EUR" });
    const actionsCell = document.querySelector("tr > td:first-child");
    const assetCell = document.querySelector("tr > td:nth-child(2)");
    expect(actionsCell?.querySelector("#action-record-deposit-asset-1")).toBeInTheDocument();
    expect(actionsCell?.querySelector("#action-view-transactions-asset-1")).toBeInTheDocument();
    expect(assetCell).toHaveTextContent("Cash");
    expect(actionsCell?.firstElementChild).toHaveClass("flex");
  });

  // TODO-001 — jsdom has no layout: these assert the pinning classes; the scrolling
  // itself is checked on the real app by e2e/account_details/holdings_scrollbar.test.ts.
  // TODO-001 — the actions and the asset stay pinned at the left edge while the table
  // scrolls sideways, on an opaque background; the columns after them scroll.
  it("TODO-001 pins the asset line's actions and asset cells on an opaque background", () => {
    renderInTable(baseRow);
    const actionsCell = document.querySelector("tr > td:first-child");
    const assetCell = document.querySelector("tr > td:nth-child(2)");
    expect(actionsCell?.querySelector("#action-buy-asset-1")).toBeInTheDocument();
    expect(actionsCell).toHaveClass("sticky", "left-0", "bg-m3-surface-container-low");
    expect(assetCell).toHaveClass("sticky", "left-[148px]", "bg-m3-surface-container-low");
    expect(document.querySelector("tr > td:nth-child(3)")).not.toHaveClass("sticky");
  });

  // ACD-052B — cells in the table's order: actions, asset, quantity, avg. price, realized,
  // price, current value.
  it.each(["2,368.50", "0.00"])(
    "#1626 shows the cash, %s, under Current value and nothing under Quantity",
    (cash) => {
      renderInTable({ ...baseRow, isCash: true, quantity: cash });
      const cells = document.querySelectorAll("td");
      expect(cells[2]).toBeEmptyDOMElement();
      expect(cells[6]).toHaveTextContent(cash);
    },
  );

  it("TODO-001 pins the cash line's actions and asset cells", () => {
    renderInTable({ ...baseRow, isCash: true, assetName: "Cash", assetReference: "EUR" });
    const actionsCell = document.querySelector("tr > td:first-child");
    const assetCell = document.querySelector("tr > td:nth-child(2)");
    expect(actionsCell?.querySelector("#action-record-deposit-asset-1")).toBeInTheDocument();
    expect(actionsCell).toHaveClass("sticky", "left-0");
    expect(assetCell).toHaveClass("sticky", "left-[148px]");
    expect(document.querySelector("tr > td:nth-child(3)")).not.toHaveClass("sticky");
  });
});

// #712 (the validated mock) — every action of the row shows its name on hover.
describe("HoldingRow — action labels (#712)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
  });

  it("shows an action's name while it is hovered", () => {
    const { container } = renderInTable(baseRow);
    fireEvent.mouseEnter(container.querySelector("#action-buy-asset-1")!);
    expect(screen.getByTestId("icon-button-label")).toHaveTextContent("transaction.action_buy");
  });
});
