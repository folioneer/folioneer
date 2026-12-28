import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Asset } from "@/bindings";
import type { StoredPerfPeriod } from "@/lib/perfPeriodStorage";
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
  periodPerformance: {
    ytd: { formatted: "5,25%", raw: 5_250_000 },
    one_year: { formatted: "-1,00%", raw: -1_000_000 },
    two_years: { formatted: "—", raw: null },
    five_years: { formatted: "—", raw: null },
    ten_years: { formatted: "—", raw: null },
  },
  dividendsReceived: "0.00",
  managementFees: "0.00",
  weightPct: "—",
  feeRatePct: null,
  totalReturnPct: "50.00%",
  totalReturnPctRaw: 50_000_000,
  isCash: false,
  staleness: { key: "mkt.staleness_today" },
  sourceLabel: "mkt.source_yahoo",
  noteText: null,
  noteHasAlarm: false,
  noteAlarmTriggered: false,
  priceOutdated: false,
  unrecordedSplits: [],
  fetchFailure: null,
  fetchFailedOn: null,
};

const renderInTable = (
  row: HoldingRowViewModel,
  readOnly = false,
  perfPeriod: StoredPerfPeriod = "since_start",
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
          onDeposit={vi.fn()}
          onWithdraw={vi.fn()}
          perfPeriod={perfPeriod}
          readOnly={readOnly}
        />
      </tbody>
    </table>,
  );

describe("HoldingRow — price cell (MKT-030, MKT-140, MKT-142)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  it("renders the current price and the source + staleness sub-line", () => {
    renderInTable(baseRow);
    expect(screen.getByText("150.00")).toBeInTheDocument();
    expect(screen.getByText("mkt.source_yahoo")).toBeInTheDocument();
    expect(screen.getByText("mkt.staleness_today")).toBeInTheDocument();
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

  // WOF-050 — the write-off action opens the form with the holding's figures; the
  // read-only view and an archived asset have none.
  it("offers the write-off action with the holding's figures", () => {
    const onWriteOff = vi.fn();
    const row = (readOnly: boolean) => (
      <table>
        <tbody>
          <HoldingRow
            row={baseRow}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onWriteOff={onWriteOff}
            onPriceHistory={vi.fn()}
            readOnly={readOnly}
          />
        </tbody>
      </table>
    );
    const live = render(row(false));
    fireEvent.click(live.container.querySelector("#action-write-off-asset-1") as Element);
    expect(onWriteOff).toHaveBeenCalledWith({
      assetId: "asset-1",
      assetName: "Apple Inc",
      assetReference: "AAPL",
      heldQuantity: "2",
      averagePriceMicro: 100_000_000,
    });
    live.unmount();
    const readOnly = render(row(true));
    expect(readOnly.container.querySelector("#action-write-off-asset-1")).toBeNull();
    readOnly.unmount();
    useAppStore.setState({
      assets: [{ id: "asset-1", is_archived: true } as Asset],
      accounts: [],
    });
    const archived = render(row(false));
    expect(archived.container.querySelector("#action-write-off-asset-1")).toBeNull();
  });

  // TRF-050 — the transfer action opens the form with the holding and the sending account;
  // with no other account, or for an archived asset, there is none.
  it("offers the transfer action while another account exists", () => {
    const onTransfer = vi.fn();
    const row = () => (
      <table>
        <tbody>
          <HoldingRow
            row={baseRow}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onTransfer={onTransfer}
            onPriceHistory={vi.fn()}
          />
        </tbody>
      </table>
    );
    const accounts = [
      { id: "account-1", name: "Broker", currency: "EUR" },
      { id: "account-2", name: "Wallet", currency: "USD" },
    ] as never;
    useAppStore.setState({ assets: [], accounts });
    const live = render(row());
    fireEvent.click(live.container.querySelector("#action-transfer-asset-1") as Element);
    expect(onTransfer).toHaveBeenCalledWith({
      assetId: "asset-1",
      assetName: "Apple Inc",
      assetReference: "AAPL",
      heldQuantity: "2",
      averagePriceMicro: 100_000_000,
      accountName: "Broker",
      accountCurrency: "EUR",
    });
    live.unmount();
    useAppStore.setState({ assets: [], accounts: [accounts[0]] as never });
    const alone = render(row());
    expect(alone.container.querySelector("#action-transfer-asset-1")).toBeNull();
    alone.unmount();
    useAppStore.setState({ assets: [{ id: "asset-1", is_archived: true } as Asset], accounts });
    const archived = render(row());
    expect(archived.container.querySelector("#action-transfer-asset-1")).toBeNull();
  });

  // window.md § cash-transfer-form — the Cash row's transfer action opens the form with the
  // cash held and the sending account; with no other account, no cash held, or in the read-only
  // view, there is none.
  it("offers the cash transfer while another account exists and cash is held", () => {
    const onTransferCash = vi.fn();
    const cash = { ...baseRow, assetId: "system-cash-eur", isCash: true, heldQuantity: "500" };
    const row = (held: string, readOnly = false) => (
      <table>
        <tbody>
          <HoldingRow
            row={{ ...cash, heldQuantity: held }}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onTransferCash={onTransferCash}
            onPriceHistory={vi.fn()}
            readOnly={readOnly}
          />
        </tbody>
      </table>
    );
    const accounts = [
      { id: "account-1", name: "Broker", currency: "EUR" },
      { id: "account-2", name: "Savings", currency: "EUR" },
    ] as never;
    useAppStore.setState({ assets: [], accounts });
    const live = render(row("500"));
    fireEvent.click(
      live.container.querySelector("#action-transfer-cash-system-cash-eur") as Element,
    );
    expect(onTransferCash).toHaveBeenCalledWith({
      heldCash: "500",
      accountName: "Broker",
      accountCurrency: "EUR",
    });
    live.unmount();
    const empty = render(row("0"));
    expect(empty.container.querySelector("#action-transfer-cash-system-cash-eur")).toBeNull();
    empty.unmount();
    const readOnly = render(row("500", true));
    expect(readOnly.container.querySelector("#action-transfer-cash-system-cash-eur")).toBeNull();
    readOnly.unmount();
    useAppStore.setState({ assets: [], accounts: [accounts[0]] as never });
    const alone = render(row("500"));
    expect(alone.container.querySelector("#action-transfer-cash-system-cash-eur")).toBeNull();
  });

  // #521 (window.md § share-exchange-form) — the exchange action, after Transfer, with its
  // tooltip; none on an archived asset.
  it("opens the share exchange form from the holding's row", () => {
    const onShareExchange = vi.fn();
    const row = () => (
      <table>
        <tbody>
          <HoldingRow
            row={baseRow}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onShareExchange={onShareExchange}
            onPriceHistory={vi.fn()}
          />
        </tbody>
      </table>
    );
    const accounts = [{ id: "account-1", name: "Broker", currency: "EUR" }] as never;
    useAppStore.setState({ assets: [], accounts });
    const live = render(row());
    const action = live.container.querySelector("#action-share-exchange-asset-1") as Element;
    expect(action.getAttribute("aria-label")).toBe("share_exchange.action");
    fireEvent.click(action);
    expect(onShareExchange).toHaveBeenCalledWith(
      expect.objectContaining({ assetId: "asset-1", accountCurrency: "EUR" }),
    );
    live.unmount();
    useAppStore.setState({ assets: [{ id: "asset-1", is_archived: true } as Asset], accounts });
    const archived = render(row());
    expect(archived.container.querySelector("#action-share-exchange-asset-1")).toBeNull();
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

  // FEE-011 — the row offers "Manage fee" only when it is given a handler (the view gives
  // none when the account's parameter is off, FEE-076: AccountDetailsView.test.tsx)
  it("offers the Manage fee action only when a handler is given", () => {
    const row = (onManageFee?: () => void) => (
      <table>
        <tbody>
          <HoldingRow
            row={baseRow}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onPriceHistory={vi.fn()}
            onManageFee={onManageFee}
          />
        </tbody>
      </table>
    );
    const off = render(row());
    expect(off.container.querySelector("#action-manage-fee-asset-1")).toBeNull();
    off.unmount();
    const on = render(row(vi.fn()));
    expect(on.container.querySelector("#action-manage-fee-asset-1")).not.toBeNull();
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
    expect(screen.queryByText("mkt.source_yahoo")).not.toBeInTheDocument();
    expect(screen.queryByText("mkt.staleness_today")).not.toBeInTheDocument();
  });

  it("renders 'No price available' diagnostic when reference present but no price (MKT-032)", () => {
    renderInTable({
      ...baseRow,
      currentPrice: { kind: "no_price_available" },
      staleness: null,
      sourceLabel: null,
    });
    expect(screen.getByText("mkt.price_state.no_price_available")).toBeInTheDocument();
    expect(screen.queryByText("mkt.source_yahoo")).not.toBeInTheDocument();
    expect(screen.queryByText("mkt.staleness_today")).not.toBeInTheDocument();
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

// MKT-153/156 — the typed-by-hand toggle on the holding row (TODO-109).
describe("HoldingRow — price typed by hand toggle", () => {
  const renderWithToggle = (
    row: HoldingRowViewModel,
    onTogglePriceRefreshBlocked: (assetId: string, currentlyBlocked: boolean) => void,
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
            onTogglePriceRefreshBlocked={onTogglePriceRefreshBlocked}
          />
        </tbody>
      </table>,
    );

  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
  });

  it("offers to type the price by hand and calls the handler with currentlyBlocked=false when the price is fetched", () => {
    useAppStore.setState({
      assets: [
        { id: "asset-1", is_archived: false, price_refresh_blocked: false, currency: "USD" },
      ] as unknown as Asset[],
      accounts: [],
    });
    const toggle = vi.fn();
    renderWithToggle(baseRow, toggle);
    const button = screen.getByRole("button", { name: "mkt.typed_by_hand.action_type_by_hand" });
    expect(button.id).toBe("action-toggle-price-refresh-asset-1");
    fireEvent.click(button);
    expect(toggle).toHaveBeenCalledWith("asset-1", false);
  });

  it("offers to fetch the price automatically and calls the handler with currentlyBlocked=true when the price is typed by hand", () => {
    useAppStore.setState({
      assets: [
        { id: "asset-1", is_archived: false, price_refresh_blocked: true, currency: "USD" },
      ] as unknown as Asset[],
      accounts: [],
    });
    const toggle = vi.fn();
    renderWithToggle(baseRow, toggle);
    const button = screen.getByRole("button", {
      name: "mkt.typed_by_hand.action_fetch_automatically",
    });
    fireEvent.click(button);
    expect(toggle).toHaveBeenCalledWith("asset-1", true);
  });

  it("says under the price that it is typed by hand, only when it is (TODO-109)", () => {
    useAppStore.setState({
      assets: [
        { id: "asset-1", is_archived: false, price_refresh_blocked: true, currency: "USD" },
      ] as unknown as Asset[],
      accounts: [],
    });
    const { unmount } = renderWithToggle(baseRow, vi.fn());
    expect(document.getElementById("holding-price-typed-by-hand-asset-1")).toHaveTextContent(
      "mkt.typed_by_hand.row_label",
    );
    unmount();
    useAppStore.setState({
      assets: [
        { id: "asset-1", is_archived: false, price_refresh_blocked: false, currency: "USD" },
      ] as unknown as Asset[],
      accounts: [],
    });
    renderWithToggle(baseRow, vi.fn());
    expect(document.getElementById("holding-price-typed-by-hand-asset-1")).toBeNull();
  });

  it("says the price is typed by hand under the diagnostic when there is no price (MKT-158)", () => {
    useAppStore.setState({
      assets: [
        { id: "asset-1", is_archived: false, price_refresh_blocked: true, currency: "USD" },
      ] as unknown as Asset[],
      accounts: [],
    });
    renderWithToggle({ ...baseRow, currentPrice: { kind: "no_price_available" } }, vi.fn());
    expect(screen.getByText("mkt.price_state.no_price_available")).toBeInTheDocument();
    expect(document.getElementById("holding-price-typed-by-hand-asset-1")).toHaveTextContent(
      "mkt.typed_by_hand.row_label",
    );
  });

  it("omits the toggle entirely when no handler is provided", () => {
    render(
      <table>
        <tbody>
          <HoldingRow
            row={baseRow}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onPriceHistory={vi.fn()}
          />
        </tbody>
      </table>,
    );
    expect(
      screen.queryByRole("button", { name: "mkt.typed_by_hand.action_type_by_hand" }),
    ).toBeNull();
    expect(
      screen.queryByRole("button", { name: "mkt.typed_by_hand.action_fetch_automatically" }),
    ).toBeNull();
  });
});

describe("HoldingRow — a window with no figure (ACD-057)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
  });

  it("says on hover why a window has no figure", () => {
    renderInTable(baseRow, false, "five_years");
    const cell = document.getElementById("holding-period-performance-asset-1");
    expect(cell).toHaveTextContent("—");
    expect(cell).toHaveAttribute("title", "account_details.perf_period_none");
  });

  it("gives no such hint when the window has a figure", () => {
    renderInTable(baseRow, false, "ytd");
    expect(document.getElementById("holding-period-performance-asset-1")).not.toHaveAttribute(
      "title",
    );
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
    expect(screen.getByText("mkt.staleness_today")).toBeInTheDocument();
  });
});

describe("HoldingRow — why a price was not updated (MKT-222)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
  });

  it("says why under the price, and under a missing one", () => {
    const failure = { key: "mkt.fetch_failure.ProviderUnreachable" };
    const { unmount } = renderInTable({ ...baseRow, fetchFailure: failure });
    expect(document.getElementById("holding-price-fetch-failure-asset-1")).toHaveTextContent(
      "mkt.fetch_failure.ProviderUnreachable",
    );
    unmount();
    renderInTable({
      ...baseRow,
      currentPrice: { kind: "no_price_available" },
      fetchFailure: failure,
    });
    expect(document.getElementById("holding-price-fetch-failure-asset-1")).toBeInTheDocument();
  });

  it("mkt_222 tells on hover the day of the fetch that failed, and nothing without one", () => {
    const failure = { key: "mkt.fetch_failure.ProviderUnreachable" };
    const { unmount } = renderInTable({
      ...baseRow,
      fetchFailure: failure,
      fetchFailedOn: "2026-03-02",
    });
    expect(document.getElementById("holding-price-fetch-failure-asset-1")).toHaveAttribute(
      "title",
      "mkt.fetch_failure.tooltip",
    );
    unmount();
    renderInTable({ ...baseRow, fetchFailure: failure, fetchFailedOn: null });
    expect(document.getElementById("holding-price-fetch-failure-asset-1")).not.toHaveAttribute(
      "title",
    );
  });

  it("says nothing when the last fetch priced it", () => {
    renderInTable(baseRow);
    expect(document.getElementById("holding-price-fetch-failure-asset-1")).toBeNull();
  });
});

describe("HoldingRow — price history backfill (MKT-190)", () => {
  const renderWithBackfill = ({
    row = baseRow,
    onBackfillPriceHistory,
    isBackfillingPriceHistory,
    readOnly,
  }: {
    row?: HoldingRowViewModel;
    onBackfillPriceHistory?: (assetId: string) => void;
    isBackfillingPriceHistory?: boolean;
    readOnly?: boolean;
  }) =>
    render(
      <table>
        <tbody>
          <HoldingRow
            row={row}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onPriceHistory={vi.fn()}
            onBackfillPriceHistory={onBackfillPriceHistory}
            isBackfillingPriceHistory={isBackfillingPriceHistory}
            readOnly={readOnly}
          />
        </tbody>
      </table>,
    );

  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  it("calls the handler with the asset id from the button placed right after Price history", () => {
    const onBackfill = vi.fn();
    renderWithBackfill({ onBackfillPriceHistory: onBackfill });
    const button = document.querySelector("#action-backfill-price-history-asset-1");
    expect(button).toBeInTheDocument();
    expect(button?.getAttribute("aria-label")).toBe("mkt.backfill.action");
    expect(button?.previousElementSibling?.id).toBe("action-price-history-asset-1");
    fireEvent.click(button as Element);
    expect(onBackfill).toHaveBeenCalledWith("asset-1");
  });

  it("disables the button while the backfill runs", () => {
    renderWithBackfill({ onBackfillPriceHistory: vi.fn(), isBackfillingPriceHistory: true });
    expect(document.querySelector("#action-backfill-price-history-asset-1")).toBeDisabled();
  });

  // WOF-050 — the Cash Holding row has no write-off action.
  it("renders no write-off action on the cash row", () => {
    renderInTable({ ...baseRow, isCash: true, assetName: "Cash", assetReference: "EUR" });
    expect(document.querySelector("#action-write-off-asset-1")).toBeNull();
  });

  it("renders no button on the cash row", () => {
    renderWithBackfill({
      row: { ...baseRow, isCash: true, assetName: "Cash", assetReference: "EUR" },
      onBackfillPriceHistory: vi.fn(),
    });
    expect(document.querySelector("#action-backfill-price-history-asset-1")).toBeNull();
  });

  it("renders no button where nothing is recorded", () => {
    renderWithBackfill({ onBackfillPriceHistory: vi.fn(), readOnly: true });
    expect(document.querySelector("#action-backfill-price-history-asset-1")).toBeNull();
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

  it("opens the fee-schedule modal with asset id + name on manage-fee click (FEE-011)", () => {
    const onManageFee = vi.fn();
    renderWithManageFee(baseRow, onManageFee);
    fireEvent.click(document.querySelector("#action-manage-fee-asset-1")!);
    expect(onManageFee).toHaveBeenCalledWith("asset-1", "Apple Inc");
  });

  it("hides the manage-fee action where nothing is recorded", () => {
    renderWithManageFee(baseRow, vi.fn(), true);
    expect(document.querySelector("#action-manage-fee-asset-1")).toBeNull();
  });
});

// ---------------------------------------------------------------------------
// ACD-054 — the Performance % cell follows the selected period: since-start
// keeps the existing figure, each window reads its own value; the color
// pipeline (gain/loss by raw sign, variant for "—") is unchanged.
// ---------------------------------------------------------------------------

describe("HoldingRow — windowed performance cell (ACD-054)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  // Total Return also reads "50.00%" in baseRow; give the performance figure a
  // distinct value so the assertions target the Performance cell alone.
  const rowWithDistinctPerformance: HoldingRowViewModel = {
    ...baseRow,
    performancePct: "42.00%",
  };

  it("renders the since-start figure by default", () => {
    renderInTable(rowWithDistinctPerformance);
    expect(screen.getByText("42.00%")).toHaveClass("text-m3-gain");
  });

  it("renders the selected window's value with the gain color for a positive return", () => {
    renderInTable(rowWithDistinctPerformance, false, "ytd");
    expect(screen.queryByText("42.00%")).toBeNull();
    expect(screen.getByText("5,25%")).toHaveClass("text-m3-gain");
  });

  it("renders the selected window's value with the loss color for a negative return", () => {
    renderInTable(baseRow, false, "one_year");
    expect(screen.getByText("-1,00%")).toHaveClass("text-m3-loss");
  });

  it("renders a muted dash when the selected window is not computable (ACD-057)", () => {
    renderInTable({ ...baseRow, weightPct: "1,00%" }, false, "ten_years");
    const dash = screen.getByText("—");
    expect(dash).toHaveClass("text-m3-on-surface-variant");
  });
});

// HNO-041 — note line under the asset name: truncated text with a full-text
// tooltip, optional bell (armed outline vs triggered filled error tone).
describe("HoldingRow — note line (HNO-041)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  it("renders nothing when the holding has no note", () => {
    renderInTable(baseRow);
    expect(document.querySelector("#holding-note-asset-1")).toBeNull();
    expect(document.querySelector("#holding-note-bell-asset-1")).toBeNull();
  });

  it("renders the note text with the full text as tooltip", () => {
    renderInTable({ ...baseRow, noteText: "buy 7 shares below 150" });
    const line = document.querySelector("#holding-note-asset-1");
    expect(line).not.toBeNull();
    expect(line).toHaveTextContent("buy 7 shares below 150");
    expect(line).toHaveAttribute("title", "buy 7 shares below 150");
    // Single truncated line — the text span carries the truncate class.
    expect(line?.querySelector(".truncate")).not.toBeNull();
  });

  it("renders no bell when the note carries no alarm", () => {
    renderInTable({ ...baseRow, noteText: "plain note" });
    expect(document.querySelector("#holding-note-bell-asset-1")).toBeNull();
  });

  it("renders the armed bell in the on-surface-variant tone (not triggered)", () => {
    renderInTable({ ...baseRow, noteText: "alert note", noteHasAlarm: true });
    const bell = document.querySelector("#holding-note-bell-asset-1");
    expect(bell).not.toBeNull();
    expect(bell?.getAttribute("class")).toContain("text-m3-on-surface-variant");
    expect(bell?.getAttribute("class")).not.toContain("text-m3-error");
    expect(bell).toHaveAttribute("aria-label", "holding_note.bell_armed");
  });

  it("renders the triggered bell filled in the error tone (HNO-030)", () => {
    renderInTable({
      ...baseRow,
      noteText: "alert note",
      noteHasAlarm: true,
      noteAlarmTriggered: true,
    });
    const bell = document.querySelector("#holding-note-bell-asset-1");
    expect(bell).not.toBeNull();
    expect(bell?.getAttribute("class")).toContain("text-m3-error");
    expect(bell?.getAttribute("class")).toContain("fill-current");
    expect(bell).toHaveAttribute("aria-label", "holding_note.bell_triggered");
  });
});

// HNO-042 — Note action on the holding row (non-cash active rows; hidden for
// archived assets and where nothing is recorded — mirrors the split gating).
describe("HoldingRow — note action (HNO-042)", () => {
  const renderWithNote = (
    row: HoldingRowViewModel,
    onNote: (assetId: string) => void,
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
            onNote={onNote}
            readOnly={readOnly}
          />
        </tbody>
      </table>,
    );

  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
  });

  it("renders the note button with its stable id and calls onNote with the asset id", () => {
    const onNote = vi.fn();
    renderWithNote(baseRow, onNote);
    const button = screen.getByRole("button", { name: "account_details.action_note" });
    expect(button.id).toBe("action-note-asset-1");
    fireEvent.click(button);
    expect(onNote).toHaveBeenCalledWith("asset-1");
  });

  // HNO-042 (#812) — the Note action stays on an archived holding: its note can still be
  // read, edited or removed (HNO-011 does not check archiving).
  it("offers the note button when the asset is archived", () => {
    useAppStore.setState({
      assets: [{ id: "asset-1", is_archived: true, currency: "USD" }] as unknown as Asset[],
      accounts: [],
    });
    const onNote = vi.fn();
    renderWithNote(baseRow, onNote);
    fireEvent.click(screen.getByRole("button", { name: "account_details.action_note" }));
    expect(onNote).toHaveBeenCalledWith("asset-1");
  });

  it("hides the note button where nothing is recorded", () => {
    renderWithNote(baseRow, vi.fn(), true);
    expect(document.querySelector("#action-note-asset-1")).toBeNull();
  });

  it("does not render the note button on the cash row", () => {
    const cashRow: HoldingRowViewModel = {
      ...baseRow,
      assetId: "system-cash-eur",
      assetReference: "EUR",
      isCash: true,
    };
    renderWithNote(cashRow, vi.fn());
    expect(document.querySelector("#action-note-system-cash-eur")).toBeNull();
  });
});

// SPL-061 — Split action on the holding row (non-cash active rows; hidden for
// archived assets and where nothing is recorded).
describe("HoldingRow — split action (SPL-061)", () => {
  const renderWithSplit = (
    row: HoldingRowViewModel,
    onSplit: (assetId: string) => void,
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
            onSplit={onSplit}
            readOnly={readOnly}
          />
        </tbody>
      </table>,
    );

  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
  });

  it("renders the split button with its stable id and calls onSplit with the asset id", () => {
    const onSplit = vi.fn();
    renderWithSplit(baseRow, onSplit);
    const button = screen.getByRole("button", { name: "transaction.action_split" });
    expect(button.id).toBe("action-split-asset-1");
    fireEvent.click(button);
    expect(onSplit).toHaveBeenCalledWith("asset-1");
  });

  it("hides the split button when the asset is archived", () => {
    useAppStore.setState({
      assets: [{ id: "asset-1", is_archived: true, currency: "USD" }] as unknown as Asset[],
      accounts: [],
    });
    renderWithSplit(baseRow, vi.fn());
    expect(document.querySelector("#action-split-asset-1")).toBeNull();
  });

  it("hides the split button where nothing is recorded", () => {
    renderWithSplit(baseRow, vi.fn(), true);
    expect(document.querySelector("#action-split-asset-1")).toBeNull();
  });

  it("does not render the split button on the cash row", () => {
    const cashRow: HoldingRowViewModel = {
      ...baseRow,
      assetId: "system-cash-eur",
      assetReference: "EUR",
      isCash: true,
    };
    renderWithSplit(cashRow, vi.fn());
    expect(document.querySelector("#action-split-system-cash-eur")).toBeNull();
  });

  // FRA-010 — a fraction sold for cash is recorded on its own from the row, where Split is.
  it("renders the fraction button after Split and calls onFraction with the asset id", () => {
    const onFraction = vi.fn();
    render(
      <table>
        <tbody>
          <HoldingRow
            row={baseRow}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onPriceHistory={vi.fn()}
            onSplit={vi.fn()}
            onFraction={onFraction}
          />
        </tbody>
      </table>,
    );
    const button = screen.getByRole("button", { name: "fraction.action" });
    expect(button.id).toBe("action-fraction-asset-1");
    expect(button.previousElementSibling?.id).toBe("action-split-asset-1");
    fireEvent.click(button);
    expect(onFraction).toHaveBeenCalledWith("asset-1");
  });

  it("hides the fraction button for an archived asset, the cash row and where nothing is recorded", () => {
    const renderWithFraction = (row: HoldingRowViewModel, readOnly = false) =>
      render(
        <table>
          <tbody>
            <HoldingRow
              row={row}
              accountId="account-1"
              onBuy={vi.fn()}
              onSell={vi.fn()}
              onPriceHistory={vi.fn()}
              onFraction={vi.fn()}
              readOnly={readOnly}
            />
          </tbody>
        </table>,
      );
    renderWithFraction(baseRow, true);
    expect(document.querySelector("#action-fraction-asset-1")).toBeNull();
    renderWithFraction({
      ...baseRow,
      assetId: "system-cash-eur",
      assetReference: "EUR",
      isCash: true,
    });
    expect(document.querySelector("#action-fraction-system-cash-eur")).toBeNull();
    useAppStore.setState({
      assets: [{ id: "asset-1", is_archived: true, currency: "USD" }] as unknown as Asset[],
      accounts: [],
    });
    renderWithFraction(baseRow);
    expect(document.querySelector("#action-fraction-asset-1")).toBeNull();
  });

  // TODO-005 — the actions come first on the asset line, before the asset name, and
  // their buttons fill two rows.
  it("TODO-005 puts the asset line's actions in the first cell, before the asset, on two rows", () => {
    renderInTable(baseRow);
    const actionsCell = document.querySelector("tr > td:first-child");
    const assetCell = document.querySelector("tr > td:nth-child(2)");
    expect(actionsCell?.querySelector("#action-buy-asset-1")).toBeInTheDocument();
    expect(actionsCell?.querySelector("#action-view-transactions-asset-1")).toBeInTheDocument();
    expect(assetCell).toHaveTextContent("Apple Inc");
    expect(actionsCell?.firstElementChild).toHaveClass("grid-rows-2", "grid-flow-col");
  });

  // TODO-005 — the cash line follows the same order: deposit, withdrawal and history first.
  it("TODO-005 puts the cash line's actions in the first cell, before the asset, on two rows", () => {
    renderInTable({ ...baseRow, isCash: true, assetName: "Cash", assetReference: "EUR" });
    const actionsCell = document.querySelector("tr > td:first-child");
    const assetCell = document.querySelector("tr > td:nth-child(2)");
    expect(actionsCell?.querySelector("#action-record-deposit-asset-1")).toBeInTheDocument();
    expect(actionsCell?.querySelector("#action-view-transactions-asset-1")).toBeInTheDocument();
    expect(assetCell).toHaveTextContent("Cash");
    expect(actionsCell?.firstElementChild).toHaveClass("grid-rows-2", "grid-flow-col");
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
    expect(assetCell).toHaveClass("sticky", "left-[260px]", "bg-m3-surface-container-low");
    expect(document.querySelector("tr > td:nth-child(3)")).not.toHaveClass("sticky");
  });

  it("TODO-001 pins the cash line's actions and asset cells", () => {
    renderInTable({ ...baseRow, isCash: true, assetName: "Cash", assetReference: "EUR" });
    const actionsCell = document.querySelector("tr > td:first-child");
    const assetCell = document.querySelector("tr > td:nth-child(2)");
    expect(actionsCell?.querySelector("#action-record-deposit-asset-1")).toBeInTheDocument();
    expect(actionsCell).toHaveClass("sticky", "left-0");
    expect(assetCell).toHaveClass("sticky", "left-[260px]");
    expect(document.querySelector("tr > td:nth-child(3)")).not.toHaveClass("sticky");
  });
});

describe("HoldingRow — an unrecorded split (MKT-233)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
    navigateMock.mockClear();
  });

  const withSplits: HoldingRowViewModel = {
    ...baseRow,
    unrecordedSplits: [
      { date: "2022-07-18", new: 20, old: 1 },
      { date: "2024-03-04", new: 1, old: 10 },
    ],
  };

  const renderWithSplit = (
    row: HoldingRowViewModel,
    onSplit = vi.fn(),
    readOnly = false,
    onSplitMark = vi.fn(),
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
            onSplit={onSplit}
            onSplitMark={onSplitMark}
            readOnly={readOnly}
          />
        </tbody>
      </table>,
    );

  it("says each unrecorded split under the asset name", () => {
    renderWithSplit(withSplits);
    expect(document.getElementById("holding-unrecorded-split-asset-1-2022-07-18")).toBeTruthy();
    expect(document.getElementById("holding-unrecorded-split-asset-1-2024-03-04")).toBeTruthy();
  });

  it("opens the split form filled with the split's date and ratio", () => {
    const onSplit = vi.fn();
    renderWithSplit(withSplits, onSplit);
    const record = document.getElementById("action-record-unrecorded-split-asset-1-2024-03-04");
    if (!record) throw new Error("the record action is missing");
    fireEvent.click(record);
    expect(onSplit).toHaveBeenCalledWith("asset-1", { date: "2024-03-04", new: 1, old: 10 });
  });

  it("says nothing without an unrecorded split", () => {
    renderWithSplit(baseRow);
    expect(document.querySelector("[id^='holding-unrecorded-split-']")).toBeNull();
  });

  it("keeps the line but offers no shortcut where nothing is recorded", () => {
    renderWithSplit(withSplits, vi.fn(), true);
    expect(document.getElementById("holding-unrecorded-split-asset-1-2022-07-18")).toBeTruthy();
    expect(document.querySelector("[id^='action-record-unrecorded-split-']")).toBeNull();
    expect(document.querySelector("[id^='action-dismiss-unrecorded-split-']")).toBeNull();
  });

  // Mock #878, MKT-235 — the warning's second way out.
  it("marks the split of its own line as handled", () => {
    const onSplitMark = vi.fn();
    renderWithSplit(withSplits, vi.fn(), false, onSplitMark);
    const mark = document.getElementById("action-dismiss-unrecorded-split-asset-1-2024-03-04");
    if (!mark) throw new Error("the mark action is missing");
    fireEvent.click(mark);
    expect(onSplitMark).toHaveBeenCalledWith("asset-1", "2024-03-04");
  });

  it("names each action by the sentence of its own warning", () => {
    renderWithSplit(withSplits);
    for (const action of ["action-record", "action-dismiss"]) {
      const link = document.getElementById(`${action}-unrecorded-split-asset-1-2024-03-04`);
      const described = link?.getAttribute("aria-describedby") ?? "";
      expect(described).toBe("holding-unrecorded-split-label-asset-1-2024-03-04");
      expect(document.getElementById(described)).toHaveTextContent(
        "mkt.unrecorded_split.row_label",
      );
    }
  });

  // Mock #878 — the mark follows the split action: an archived asset offers neither.
  it("keeps the line but offers neither action on an archived asset", () => {
    useAppStore.setState({
      assets: [{ id: "asset-1", is_archived: true } as Asset],
      accounts: [],
    });
    renderWithSplit(withSplits);
    expect(document.getElementById("holding-unrecorded-split-asset-1-2022-07-18")).toBeTruthy();
    expect(document.querySelector("[id^='action-record-unrecorded-split-']")).toBeNull();
    expect(document.querySelector("[id^='action-dismiss-unrecorded-split-']")).toBeNull();
  });
});

describe("HoldingRow — lots (#515, the validated mock)", () => {
  beforeEach(() => {
    useAppStore.setState({ assets: [], accounts: [] });
  });

  // The Lots action shows only when the account offers lots, and opens this holding's.
  it("offers the holding's lots only when the account has them", () => {
    const onLots = vi.fn();
    const { container, unmount } = render(
      <table>
        <tbody>
          <HoldingRow
            row={baseRow}
            accountId="account-1"
            onBuy={vi.fn()}
            onSell={vi.fn()}
            onPriceHistory={vi.fn()}
            onLots={onLots}
          />
        </tbody>
      </table>,
    );
    const action = container.querySelector("#action-lots-asset-1");
    expect(action).not.toBeNull();
    fireEvent.click(action as Element);
    expect(onLots).toHaveBeenCalledWith("asset-1");
    unmount();
    const { container: without } = renderInTable(baseRow);
    expect(without.querySelector("#action-lots-asset-1")).toBeNull();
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
