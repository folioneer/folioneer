import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useAppStore } from "@/lib/store";
import { AccountDetailsView } from "./AccountDetailsView";

// ── Controlled orchestration hook ───────────────────────────────────────────
const { mockUseAccountDetailsView, mockUseRefreshAccountPrices, mockUsePinnedScrollbar } =
  vi.hoisted(() => ({
    mockUseAccountDetailsView: vi.fn(),
    mockUseRefreshAccountPrices: vi.fn(),
    mockUsePinnedScrollbar: vi.fn(),
  }));

vi.mock("./useAccountDetailsView", () => ({
  useAccountDetailsView: () => mockUseAccountDetailsView(),
}));

vi.mock("./usePinnedScrollbar", () => ({
  usePinnedScrollbar: () => mockUsePinnedScrollbar(),
}));

vi.mock("../refresh_prices/useRefreshAccountPrices", () => ({
  useRefreshAccountPrices: () => mockUseRefreshAccountPrices(),
}));

vi.mock("@tanstack/react-router", () => ({
  useParams: () => ({ accountId: "acc-1" }),
  useSearch: () => ({}),
  useNavigate: () => vi.fn(),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

vi.mock("@/lib/logger", () => ({ logger: { info: vi.fn(), error: vi.fn() } }));

// Stub the child modals / rows so the view renders in isolation (no gateway,
// no Tauri, no nested hooks) — this test exercises AccountDetailsView's own JSX.
vi.mock("../buy_transaction/BuyTransactionModal", () => ({ BuyTransactionModal: () => null }));
vi.mock("../sell_transaction/SellTransactionModal", () => ({ SellTransactionModal: () => null }));
vi.mock("../deposit_transaction/DepositTransactionModal", () => ({
  DepositTransactionModal: () => <div data-testid="deposit-modal-mounted" />,
}));
vi.mock("../account_fee_transaction/AccountFeeModal", () => ({
  AccountFeeModal: () => <div data-testid="account-fee-modal-mounted" />,
}));
vi.mock("../withdrawal_transaction/WithdrawalTransactionModal", () => ({
  WithdrawalTransactionModal: () => <div data-testid="withdrawal-modal-mounted" />,
}));
vi.mock("../open_balance/OpenBalanceModal", () => ({ OpenBalanceModal: () => null }));
vi.mock("../price_history/PriceHistoryModal", () => ({
  PriceHistoryModal: (props: Record<string, unknown>) => {
    priceWindowProps.push(props);
    return null;
  },
}));
vi.mock("../return_of_capital_transaction/ReturnOfCapitalModal", () => ({
  ReturnOfCapitalModal: () => <div data-testid="return-of-capital-modal-mounted" />,
}));

vi.mock("../dividend_transaction/DividendTransactionModal", () => ({
  DividendTransactionModal: ({ initialAssetId }: { initialAssetId: string }) => (
    <div data-testid="dividend-modal-mounted" data-paying={initialAssetId} />
  ),
}));
vi.mock("../management_fee_transaction/ManagementFeeModal", () => ({
  ManagementFeeModal: () => <div data-testid="management-fee-modal-mounted" />,
}));
vi.mock("../interest_transaction/InterestModal", () => ({
  InterestModal: () => <div data-testid="interest-modal-mounted" />,
}));
vi.mock("../fee_schedule/FeeScheduleModal", () => ({
  FeeScheduleModal: () => <div data-testid="fee-schedule-modal-mounted" />,
}));
// The rows are stubbed; they record the callbacks the view hands them, since a row
// renders an action only when its callback is there (MKT-212).
const { rowProps, closedRowProps, priceWindowProps } = vi.hoisted(() => ({
  priceWindowProps: [] as Record<string, unknown>[],
  rowProps: [] as Record<string, unknown>[],
  closedRowProps: [] as Record<string, unknown>[],
}));
vi.mock("./HoldingRow", () => ({
  HoldingRow: (props: Record<string, unknown>) => {
    rowProps.push(props);
    return <tr data-testid="holding-row" />;
  },
}));
vi.mock("./ClosedHoldingRow", () => ({
  ClosedHoldingRow: (props: Record<string, unknown>) => {
    closedRowProps.push(props);
    return <tr />;
  },
}));

/** What the header's buttons open. */
const headerHandlers = {
  handleOpenBalanceOpen: vi.fn(),
  handleFreeSharesOpen: vi.fn(),
  handleManagementFeeOpen: vi.fn(),
  handleInterestOpen: vi.fn(),
};

const handlers = {
  handleDepositOpen: vi.fn(),
  handleWithdrawalOpen: vi.fn(),
  handleDividendOpen: vi.fn(),
  handleReturnOfCapitalOpen: vi.fn(),
  handleAddTransaction: vi.fn(),
};

/** What `usePinnedScrollbar` reports; unmeasured by default, as under jsdom (TODO-022). */
const pinnedScrollbar = (overrides: Record<string, unknown> = {}) => ({
  scrollAreaRef: { current: null },
  scrollbarRef: { current: null },
  scrollbar: {
    viewportWidth: 0,
    closedStaysPut: false,
    trackOffset: 0,
    scrollRange: 0,
    spacerWidth: 0,
    visible: false,
    ...overrides,
  },
});

beforeEach(() => {
  useAppStore.setState({ hasExternalProvider: true });
  mockUsePinnedScrollbar.mockReturnValue(pinnedScrollbar());
});

const makeView = ({
  headerForms = {},
  holdingForms = {},
  ...overrides
}: Record<string, unknown> & { headerForms?: object; holdingForms?: object } = {}) => ({
  isLoading: false,
  error: null,
  retry: vi.fn(),
  summary: {
    accountName: "Main",
    totalGlobalValue: "1.100,00",
    outdatedPriceCount: 0,
    isEmpty: false,
    isAllClosed: false,
    hasClosedHoldings: false,
  },
  holdings: [],
  closedHoldings: [],
  accountCurrency: "EUR",
  managementFeesEnabled: true,
  hasNonCashActiveHoldings: false,
  hasClosedHoldings: false,
  activeNonCashHoldings: [],
  payingAssets: [],
  buyTarget: null,
  sellTarget: null,
  historyTarget: null,
  depositOpen: false,
  withdrawalOpen: false,
  dividendOpen: false,
  returnOfCapitalOpen: false,
  headerForms: { ...headerHandlers, interestEligibleHoldings: [], ...headerForms },
  holdingForms: { handleFeeScheduleOpen: vi.fn(), ...holdingForms },
  ...handlers,
  handleBuyOpen: vi.fn(),
  handleBuyClose: vi.fn(),
  handleBuySuccess: vi.fn(),
  handleSellOpen: vi.fn(),
  handleSellClose: vi.fn(),
  handleSellSuccess: vi.fn(),
  handlePriceHistory: vi.fn(),
  handleHistoryClose: vi.fn(),
  handleDepositClose: vi.fn(),
  handleDepositSuccess: vi.fn(),
  handleWithdrawalClose: vi.fn(),
  handleWithdrawalSuccess: vi.fn(),
  handleDividendClose: vi.fn(),
  handleDividendSuccess: vi.fn(),
  handleTogglePriceRefreshBlocked: vi.fn(),
  handleBackfillPriceHistory: vi.fn(),
  backfillingAssetIds: [],
  // The view is read-only in an archived account and in the demo (DEM-020).
  readOnly: false,
  ...overrides,
});

describe("AccountDetailsView — header actions (#864's mock)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockUseRefreshAccountPrices.mockReturnValue({ isPending: false, refresh: vi.fn() });
    mockUseAccountDetailsView.mockReturnValue(makeView());
  });

  it("renders the record actions as direct buttons — no dropdown trigger", () => {
    render(<AccountDetailsView />);
    expect(document.querySelector("#account-details-add-menu")).toBeNull();
    expect(document.querySelector("#add-menu-open-balance")).toBeInTheDocument();
    expect(document.querySelector("#add-menu-import")).toBeInTheDocument();
    expect(document.querySelector("#add-menu-dividend")).toBeInTheDocument();
    expect(document.querySelector("#add-menu-free-shares")).toBeInTheDocument();
  });

  it("shows Open balance / Dividend / Free shares, with NO cash actions (#864's mock / CSH-019)", () => {
    render(<AccountDetailsView />);
    // CSH-019 — cash Deposit/Withdraw live on the cash row, not the header.
    expect(document.querySelector("#add-menu-deposit")).toBeNull();
    expect(document.querySelector("#add-menu-withdraw")).toBeNull();
    expect(document.querySelector("#add-menu-open-balance")).toBeInTheDocument();
    expect(document.querySelector("#add-menu-dividend")).toBeInTheDocument();
    expect(document.querySelector("#add-menu-free-shares")).toBeInTheDocument();
  });

  it("invokes the dividend handler when the Dividend button is clicked (#864's mock)", () => {
    render(<AccountDetailsView />);
    fireEvent.click(document.querySelector("#add-menu-dividend")!);
    expect(handlers.handleDividendOpen).toHaveBeenCalledTimes(1);
  });

  // #554's mock — the return of capital's button, right after the dividend's.
  it("routes the Return of capital button, the dividend's neighbour, to its handler", () => {
    render(<AccountDetailsView />);
    const button = document.querySelector("#add-menu-return-of-capital");
    expect(document.querySelector("#add-menu-dividend")?.nextElementSibling).toBe(button);
    fireEvent.click(button as Element);
    expect(handlers.handleReturnOfCapitalOpen).toHaveBeenCalledTimes(1);
  });

  it("mounts the return of capital's form only while it is open (#554's mock)", () => {
    const { rerender } = render(<AccountDetailsView />);
    expect(screen.queryByTestId("return-of-capital-modal-mounted")).toBeNull();

    mockUseAccountDetailsView.mockReturnValue(makeView({ returnOfCapitalOpen: true }));
    rerender(<AccountDetailsView />);
    expect(screen.getByTestId("return-of-capital-modal-mounted")).toBeInTheDocument();
  });

  it("routes the Open balance button to its handler", () => {
    render(<AccountDetailsView />);
    fireEvent.click(document.querySelector("#add-menu-open-balance")!);
    expect(headerHandlers.handleOpenBalanceOpen).toHaveBeenCalledTimes(1);
  });

  it("routes the Free shares button to its handler (#864's mock)", () => {
    render(<AccountDetailsView />);
    fireEvent.click(document.querySelector("#add-menu-free-shares")!);
    expect(headerHandlers.handleFreeSharesOpen).toHaveBeenCalledTimes(1);
  });

  it("mounts the dividend modal only when dividendOpen is true (#864's mock, #734's mock)", () => {
    const { rerender } = render(<AccountDetailsView />);
    expect(screen.queryByTestId("dividend-modal-mounted")).toBeNull();

    mockUseAccountDetailsView.mockReturnValue(
      makeView({ dividendOpen: true, dividendAssetId: "asset-1" }),
    );
    rerender(<AccountDetailsView />);
    // DIV-013 — with the asset it was asked from
    expect(screen.getByTestId("dividend-modal-mounted")).toHaveAttribute("data-paying", "asset-1");
  });

  it("mounts the deposit modal only while depositOpen is true (CSH-022)", () => {
    const { rerender } = render(<AccountDetailsView />);
    expect(screen.queryByTestId("deposit-modal-mounted")).toBeNull();

    mockUseAccountDetailsView.mockReturnValue(makeView({ depositOpen: true }));
    rerender(<AccountDetailsView />);
    expect(screen.getByTestId("deposit-modal-mounted")).toBeInTheDocument();
  });

  it("mounts the account fee modal only while accountFeeOpen is true", () => {
    const { rerender } = render(<AccountDetailsView />);
    expect(screen.queryByTestId("account-fee-modal-mounted")).toBeNull();

    mockUseAccountDetailsView.mockReturnValue(makeView({ accountFeeOpen: true }));
    rerender(<AccountDetailsView />);
    expect(screen.getByTestId("account-fee-modal-mounted")).toBeInTheDocument();
  });

  it("mounts the withdrawal modal only while withdrawalOpen is true (CSH-032)", () => {
    const { rerender } = render(<AccountDetailsView />);
    expect(screen.queryByTestId("withdrawal-modal-mounted")).toBeNull();

    mockUseAccountDetailsView.mockReturnValue(makeView({ withdrawalOpen: true }));
    rerender(<AccountDetailsView />);
    expect(screen.getByTestId("withdrawal-modal-mounted")).toBeInTheDocument();
  });

  it("renders the Dividends and Total Return column headers when holdings exist (DIV-072)", () => {
    mockUseAccountDetailsView.mockReturnValue(
      makeView({ hasNonCashActiveHoldings: true, holdings: [{ assetId: "a1" }] }),
    );
    render(<AccountDetailsView />);
    expect(screen.getByText("account_details.column_dividends_received")).toBeInTheDocument();
    expect(screen.getByText("account_details.column_total_return_pct")).toBeInTheDocument();
    expect(screen.getByTestId("holding-row")).toBeInTheDocument();
  });
});

describe("AccountDetailsView — add-transaction FAB (ACD-035/036)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockUseRefreshAccountPrices.mockReturnValue({ isPending: false, refresh: vi.fn() });
  });

  it("renders a single add-transaction FAB and triggers handleAddTransaction on click", () => {
    mockUseAccountDetailsView.mockReturnValue(makeView());
    render(<AccountDetailsView />);

    const fab = screen.getByRole("button", { name: "account_details.add_transaction" });
    fireEvent.click(fab);
    expect(handlers.handleAddTransaction).toHaveBeenCalledTimes(1);
  });

  it("shows the FAB in the empty state with no inline CTA button", () => {
    // No non-cash active holdings → the asset-positions empty message renders
    // (the always-present cash row is excluded from the count, CSH-098).
    mockUseAccountDetailsView.mockReturnValue(
      makeView({
        summary: { ...makeView().summary, isEmpty: true },
        hasNonCashActiveHoldings: false,
      }),
    );
    render(<AccountDetailsView />);

    expect(screen.getByText("account_details.empty_no_positions")).toBeInTheDocument();
    // The only add-transaction affordance is the FAB (exactly one).
    expect(screen.getAllByRole("button", { name: "account_details.add_transaction" })).toHaveLength(
      1,
    );
  });

  it("shows 'All positions closed' when closed holdings exist but no active non-cash (ACD-034)", () => {
    mockUseAccountDetailsView.mockReturnValue(
      makeView({
        summary: { ...makeView().summary, isAllClosed: true },
        hasNonCashActiveHoldings: false,
        hasClosedHoldings: true,
      }),
    );
    render(<AccountDetailsView />);
    expect(screen.getByText("account_details.empty_all_closed")).toBeInTheDocument();
    expect(screen.queryByText("account_details.empty_no_positions")).toBeNull();
  });
});

// TODO-005 — Actions is the first column of both holdings tables, before Asset.
describe("AccountDetailsView — column order (TODO-005)", () => {
  it("heads the active and closed tables with Actions, then Asset", () => {
    mockUseAccountDetailsView.mockReturnValue(makeView({ hasClosedHoldings: true }));
    render(<AccountDetailsView />);
    const toggle = document.querySelector("#account-closed-positions-toggle");
    expect(toggle).toBeInTheDocument();
    if (toggle?.getAttribute("aria-expanded") === "false") fireEvent.click(toggle);

    const tables = document.querySelectorAll("table");
    expect(tables).toHaveLength(2);
    for (const table of tables) {
      const headers = [...table.querySelectorAll("thead th")].map((th) => th.textContent);
      expect(headers.slice(0, 2)).toEqual([
        "transaction.column_actions",
        "account_details.column_asset",
      ]);
    }
  });
});

// TODO-021 — the closed table has few columns, so its Asset column must not take a share of
// the spare width; jsdom has no layout, so this asserts the shrink-to-fit classes and the
// committed screenshots show the width.
describe("AccountDetailsView — closed table Asset column (TODO-021)", () => {
  it("sizes the closed table's Asset header to its content, leaving the active table's alone", () => {
    mockUseAccountDetailsView.mockReturnValue(makeView({ hasClosedHoldings: true }));
    render(<AccountDetailsView />);
    const toggle = document.querySelector("#account-closed-positions-toggle");
    expect(toggle).toBeInTheDocument();
    if (toggle?.getAttribute("aria-expanded") === "false") fireEvent.click(toggle);

    const tables = document.querySelectorAll("table");
    expect(tables).toHaveLength(2);
    const [activeTable, closedTable] = tables;
    const activeAssetHeader = activeTable?.querySelector("thead th:nth-child(2)");
    const closedAssetHeader = closedTable?.querySelector("thead th:nth-child(2)");
    expect(closedAssetHeader).toHaveTextContent("account_details.column_asset");
    expect(closedAssetHeader).toHaveClass("w-px", "whitespace-nowrap");
    expect(activeAssetHeader).not.toHaveClass("w-px");
  });
});

// TODO-001 — jsdom has no layout: these assert the pinning classes; the scrolling itself
// is checked on the real app by e2e/account_details/holdings_scrollbar.test.ts.
// TODO-001 — Actions and Asset stay pinned while the tables scroll sideways, and both
// tables scroll in the view's one content area, so the header sticks and a single
// horizontal scrollbar stays in view.
describe("AccountDetailsView — pinned columns (TODO-001)", () => {
  const renderWithClosedOpen = () => {
    mockUseAccountDetailsView.mockReturnValue(makeView({ hasClosedHoldings: true }));
    render(<AccountDetailsView />);
    const toggle = document.querySelector("#account-closed-positions-toggle");
    expect(toggle).toBeInTheDocument();
    if (toggle?.getAttribute("aria-expanded") === "false") fireEvent.click(toggle);
    const tables = document.querySelectorAll("table");
    expect(tables).toHaveLength(2);
    return { toggle, tables };
  };

  it("pins the Actions and Asset headers of both tables, and nothing after them", () => {
    const { tables } = renderWithClosedOpen();
    for (const table of tables) {
      const headers = table.querySelectorAll("thead th");
      expect(headers[0]).toHaveClass("sticky", "left-0");
      expect(headers[1]).toHaveClass("sticky", "left-[148px]");
      expect(headers[2]).not.toHaveClass("left-0");
      // Above the pinned body cells (z-10), which scroll up under the header.
      expect(table.querySelector("thead")).toHaveClass("z-20");
    }
  });

  it("scrolls both tables in the one content area rather than a box of their own", () => {
    const { tables } = renderWithClosedOpen();
    expect(tables[0]?.parentElement).not.toHaveClass("m3-table-container");
    const scrollers = [...tables].map((table) => table.closest(".overflow-auto"));
    expect(scrollers[0]).not.toBeNull();
    expect(scrollers[0]).toBe(scrollers[1]);
    // The active table's wrapper grows to its table, so row backgrounds span the whole
    // scrolled width; the column grows with it, which gives the closed section room to
    // stay put (TODO-022).
    expect(tables[0]?.parentElement).toHaveClass("w-max", "min-w-full");
    expect(tables[0]?.parentElement?.parentElement).toHaveClass("w-max", "min-w-full");
  });

  // TODO-022 — jsdom has no layout: these assert what the view does with the geometry its
  // hook reports; the scrolling itself is proven by the E2E scenario.
  it("TODO-022 holds the closed section at the window's width and keeps it put when it fits", () => {
    mockUsePinnedScrollbar.mockReturnValue(
      pinnedScrollbar({ viewportWidth: 1100, closedStaysPut: true }),
    );
    renderWithClosedOpen();
    const section = document.querySelector("#closed-holdings-section");
    expect(section).toHaveClass("sticky", "left-0", "min-w-max");
    expect(section).toHaveStyle({ width: "1100px" });
  });

  it("TODO-022 lets a closed section too wide for the window scroll with the rest", () => {
    mockUsePinnedScrollbar.mockReturnValue(
      pinnedScrollbar({ viewportWidth: 700, closedStaysPut: false }),
    );
    renderWithClosedOpen();
    const section = document.querySelector("#closed-holdings-section");
    expect(section).toHaveStyle({ width: "700px" });
    expect(section).not.toHaveClass("sticky");
  });

  it("TODO-022 starts the scrollbar's track where the pinned block ends", () => {
    mockUsePinnedScrollbar.mockReturnValue(
      pinnedScrollbar({ viewportWidth: 1100, trackOffset: 480, spacerWidth: 1420, visible: true }),
    );
    renderWithClosedOpen();
    const scrollbar = document.querySelector("#holdings-scrollbar");
    expect(scrollbar).not.toHaveAttribute("hidden");
    expect(scrollbar).toHaveStyle({ marginLeft: "480px" });
    expect(scrollbar?.firstElementChild).toHaveStyle({ width: "1420px" });
    expect(document.querySelector("#holdings-scroll-area")).toHaveClass("pinned-scroll-area");
  });

  it("TODO-022 hides the scrollbar, from assistive tech always and from sight when nothing scrolls", () => {
    renderWithClosedOpen();
    const scrollbar = document.querySelector("#holdings-scrollbar");
    expect(scrollbar).toHaveAttribute("aria-hidden", "true");
    expect(scrollbar).toHaveAttribute("hidden");
  });

  it("keeps the closed-positions label in view while the tables scroll sideways", () => {
    const { toggle } = renderWithClosedOpen();
    expect(toggle?.textContent).toContain("account_details.closed_positions_header");
    expect(toggle?.firstElementChild).toHaveClass("sticky", "left-6");
  });
});

describe("AccountDetailsView — where nothing is recorded (ACC-061, DEM-020)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockUseRefreshAccountPrices.mockReturnValue({ isPending: false, refresh: vi.fn() });
  });

  // The account is shown as it stands today: its page asks for no date.
  it("offers no past date", () => {
    mockUseAccountDetailsView.mockReturnValue(makeView());
    render(<AccountDetailsView />);
    expect(document.querySelector("[id^='account-details-as-of']")).toBeNull();
    expect(document.querySelector("input[type='date'], [aria-label*='as_of']")).toBeNull();
  });

  it("hides the mutating controls where nothing is recorded", () => {
    mockUseAccountDetailsView.mockReturnValue(makeView({ readOnly: true }));
    render(<AccountDetailsView />);

    expect(document.querySelector("#account-details-refresh-prices")).toBeNull();
    expect(document.querySelector("#add-menu-open-balance")).toBeNull();
    expect(document.querySelector("#add-menu-import")).toBeNull();
    expect(document.querySelector("#add-menu-dividend")).toBeNull();
    expect(document.querySelector("#add-menu-return-of-capital")).toBeNull();
    expect(document.querySelector("#add-menu-free-shares")).toBeNull();
    expect(document.querySelector("#account-details-add-transaction-fab")).toBeNull();
  });

  it("keeps the mutating controls elsewhere", () => {
    mockUseAccountDetailsView.mockReturnValue(makeView());
    render(<AccountDetailsView />);
    expect(document.querySelector("#account-details-refresh-prices")).toBeInTheDocument();
    expect(document.querySelector("#add-menu-open-balance")).toBeInTheDocument();
    expect(document.querySelector("#add-menu-dividend")).toBeInTheDocument();
    expect(document.querySelector("#add-menu-free-shares")).toBeInTheDocument();
    expect(document.querySelector("#account-details-add-transaction-fab")).toBeInTheDocument();
  });
});

describe("AccountDetailsView — one performance on the page (ACD-059)", () => {
  it("offers no period and heads the column with the performance alone", () => {
    mockUseAccountDetailsView.mockReturnValue(makeView());
    render(<AccountDetailsView />);
    expect(document.querySelector("#account-details-perf-period")).toBeNull();
    expect(document.querySelector("select")).toBeNull();
    expect(screen.getByText("account_details.column_performance_pct")).toBeInTheDocument();
  });
});

describe("AccountDetailsView — header totals (#864)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockUseRefreshAccountPrices.mockReturnValue({ isPending: false, refresh: vi.fn() });
    mockUseAccountDetailsView.mockReturnValue(makeView());
  });

  // #864 (the validated mock) — the header keeps the Global Value only: no net cash input,
  // no capital brought in, no total management fees.
  it("shows the Global Value and no other total in the header (#864)", () => {
    render(<AccountDetailsView />);
    expect(screen.getByText("account_details.total_global_value", { exact: false })).toBeTruthy();
    for (const id of [
      "#account-details-total-net-cash-input",
      "#account-details-total-capital-brought-in",
      "#account-details-total-management-fees",
    ]) {
      expect(document.querySelector(id)).toBeNull();
    }
  });

  // MKT-208 — the header counts the account's outdated prices, and says nothing at zero
  it("counts the outdated prices in the header, only when there are some (MKT-208)", () => {
    const { unmount } = render(<AccountDetailsView />);
    expect(document.querySelector("#account-details-outdated-price-count")).toBeNull();
    unmount();
    mockUseAccountDetailsView.mockReturnValue(
      makeView({ summary: { ...makeView().summary, outdatedPriceCount: 2 } }),
    );
    render(<AccountDetailsView />);
    expect(document.querySelector("#account-details-outdated-price-count")).toHaveTextContent(
      "mkt.outdated.count",
    );
  });
});

describe("AccountDetailsView — management fees (#864's mock, FEE-011)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockUseRefreshAccountPrices.mockReturnValue({ isPending: false, refresh: vi.fn() });
    mockUseAccountDetailsView.mockReturnValue(makeView());
  });

  it("routes the Management fee button to its handler (#864's mock)", () => {
    render(<AccountDetailsView />);
    fireEvent.click(document.querySelector("#add-menu-management-fee")!);
    expect(headerHandlers.handleManagementFeeOpen).toHaveBeenCalledTimes(1);
  });

  // FEE-076 — a disabled account hides every % fee surface
  it("hides the fee button and column when the account has fees disabled (FEE-076)", () => {
    mockUseAccountDetailsView.mockReturnValue(makeView({ managementFeesEnabled: false }));
    render(<AccountDetailsView />);
    expect(document.querySelector("#add-menu-management-fee")).toBeNull();
    expect(screen.queryByText("account_details.column_management_fees")).toBeNull();
  });

  // FEE-076 — the rows get the "Manage fee" handler only when the account has fees enabled
  it("gives the rows a Manage fee handler only for an account with fees enabled (FEE-076)", () => {
    const holdings = [{ assetId: "a1" }];
    rowProps.length = 0;
    mockUseAccountDetailsView.mockReturnValue(makeView({ holdings }));
    render(<AccountDetailsView />);
    expect(rowProps.length).toBeGreaterThan(0);
    expect(rowProps.every((props) => typeof props.onManageFee === "function")).toBe(true);

    rowProps.length = 0;
    mockUseAccountDetailsView.mockReturnValue(makeView({ holdings, managementFeesEnabled: false }));
    render(<AccountDetailsView />);
    expect(rowProps.length).toBeGreaterThan(0);
    expect(rowProps.every((props) => props.onManageFee === undefined)).toBe(true);
  });

  // FEE-076 — an enabled account keeps the fee column header
  it("shows the Management Fees column header when the account has fees enabled (FEE-076)", () => {
    render(<AccountDetailsView />);
    expect(screen.getByText("account_details.column_management_fees")).toBeInTheDocument();
  });

  it("mounts the management-fee modal when managementFeeOpen is true (#864's mock)", () => {
    mockUseAccountDetailsView.mockReturnValue(
      makeView({ headerForms: { managementFeeOpen: true } }),
    );
    render(<AccountDetailsView />);
    expect(screen.getByTestId("management-fee-modal-mounted")).toBeInTheDocument();
  });

  it("mounts the fee-schedule modal when a target is set (FEE-011)", () => {
    mockUseAccountDetailsView.mockReturnValue(
      makeView({ holdingForms: { feeScheduleTarget: { assetId: "a1", assetName: "ETF" } } }),
    );
    render(<AccountDetailsView />);
    expect(screen.getByTestId("fee-schedule-modal-mounted")).toBeInTheDocument();
  });

  it("hides the Management fee button where nothing is recorded", () => {
    mockUseAccountDetailsView.mockReturnValue(makeView({ readOnly: true }));
    render(<AccountDetailsView />);
    expect(document.querySelector("#add-menu-management-fee")).toBeNull();
  });
});

describe("AccountDetailsView — interest (#864's mock, INT-050)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockUseRefreshAccountPrices.mockReturnValue({ isPending: false, refresh: vi.fn() });
    mockUseAccountDetailsView.mockReturnValue(makeView());
  });

  it("routes the Interest button to its handler (#864's mock)", () => {
    render(<AccountDetailsView />);
    fireEvent.click(document.querySelector("#add-menu-interest")!);
    expect(headerHandlers.handleInterestOpen).toHaveBeenCalledTimes(1);
  });

  // INT-050 — the interest surfaces are NOT gated by the fee parameter
  it("keeps the Interest button when the account has management fees disabled (INT-050)", () => {
    mockUseAccountDetailsView.mockReturnValue(makeView({ managementFeesEnabled: false }));
    render(<AccountDetailsView />);
    expect(document.querySelector("#add-menu-interest")).toBeInTheDocument();
  });

  it("mounts the interest modal when interestOpen is true (#864's mock)", () => {
    mockUseAccountDetailsView.mockReturnValue(makeView({ headerForms: { interestOpen: true } }));
    render(<AccountDetailsView />);
    expect(screen.getByTestId("interest-modal-mounted")).toBeInTheDocument();
  });

  it("hides the Interest button where nothing is recorded (#864's mock)", () => {
    mockUseAccountDetailsView.mockReturnValue(makeView({ readOnly: true }));
    render(<AccountDetailsView />);
    expect(document.querySelector("#add-menu-interest")).toBeNull();
  });
});

describe("AccountDetailsView — without an External provider (MKT-212)", () => {
  const withHoldings = () =>
    makeView({
      holdings: [{ assetId: "a1" }],
      historyTarget: { assetId: "a1", isHeld: true },
      closedHoldings: [{ assetId: "c1" }],
      summary: { ...makeView().summary, hasClosedHoldings: true },
      hasClosedHoldings: true,
    });

  beforeEach(() => {
    vi.clearAllMocks();
    rowProps.length = 0;
    closedRowProps.length = 0;
    mockUseRefreshAccountPrices.mockReturnValue({ isPending: false, refresh: vi.fn() });
  });

  afterEach(() => {
    useAppStore.setState({ hasExternalProvider: true });
  });

  it("offers the account refresh, the backfill and the choice of a price typed by hand with an External provider", () => {
    mockUseAccountDetailsView.mockReturnValue(withHoldings());
    render(<AccountDetailsView />);

    expect(document.querySelector("#account-details-refresh-prices")).toBeInTheDocument();
    expect(priceWindowProps.at(-1)?.onBackfillPriceHistory).toBeTypeOf("function");
    expect(priceWindowProps.at(-1)?.onTogglePriceRefreshBlocked).toBeTypeOf("function");
  });

  it("offers none of them with none chosen", () => {
    useAppStore.setState({ hasExternalProvider: false });
    mockUseAccountDetailsView.mockReturnValue(withHoldings());
    render(<AccountDetailsView />);

    expect(document.querySelector("#account-details-refresh-prices")).toBeNull();
    expect(priceWindowProps.at(-1)?.onBackfillPriceHistory).toBeUndefined();
    expect(priceWindowProps.at(-1)?.onTogglePriceRefreshBlocked).toBeUndefined();
    expect(closedRowProps.at(-1)?.onPriceHistory).toBeTypeOf("function");
  });
});

// MKT-075A — MKT-011's list and date are an active holding's.
describe("AccountDetailsView — whose prices are shown", () => {
  const asset = { assetId: "c1", assetName: "Ardent", assetCurrency: "EUR", isArchived: false };

  it.each([
    [true, "acc-1", ["a1", "a2"]],
    [false, null, ["c1"]],
  ])("gives a price among the holdings only for one of them (held: %s)", (isHeld, account, ids) => {
    const view = makeView({
      historyTarget: { ...asset, isHeld },
      priceableAssets: [{ assetId: "a1" }, { assetId: "a2" }],
    });
    mockUseAccountDetailsView.mockReturnValue(view);
    render(<AccountDetailsView />);
    const shown = priceWindowProps.at(-1);
    expect(shown?.accountId).toBe(account);
    expect(shown?.priceableAssets).toEqual(
      ids.map((assetId) => expect.objectContaining({ assetId })),
    );
  });

  it("gives a closed position no prices where nothing is recorded", () => {
    const view = { closedHoldings: [{ assetId: "c1" }], hasClosedHoldings: true, readOnly: true };
    mockUseAccountDetailsView.mockReturnValue(makeView(view));
    render(<AccountDetailsView />);
    expect(closedRowProps.at(-1)?.onPriceHistory).toBeUndefined();
  });
});
