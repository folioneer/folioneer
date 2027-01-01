import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AccountDetailsResponse,
  Asset,
  ClosedHoldingDetail,
  HoldingDetail,
  PriceFetchFailure,
  PriceFetchFailuresError,
  Result,
} from "@/bindings";
import { setDisplayLocale } from "@/lib/displayLocale";
import { logger } from "@/lib/logger";
import { useAppStore } from "@/lib/store";
import { useAccountDetails } from "./useAccountDetails";

const mockGetAccountDetails = vi.fn();
const mockGetPriceFetchFailures = vi.fn(
  (): Promise<Result<PriceFetchFailure[], PriceFetchFailuresError>> =>
    Promise.resolve({ status: "ok", data: [] }),
);

vi.mock("../gateway", () => ({
  accountDetailsGateway: {
    getAccountDetails: (...args: unknown[]) => mockGetAccountDetails(...args),
    getPriceFetchFailures: () => mockGetPriceFetchFailures(),
    subscribeToEvents: vi.fn(() => Promise.resolve(() => {})),
  },
  // Reads the real store so the setState-driven asset tests still drive it.
  useCachedAssets: () => useAppStore((state) => state.assets),
}));

vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn() },
}));

const makeClosedHolding = (overrides: Partial<ClosedHoldingDetail> = {}): ClosedHoldingDetail => ({
  asset_id: "closed-1",
  asset_name: "Closed Corp",
  asset_reference: "CLSD",
  realized_pnl: 5_000_000,
  dividends_received: 0,
  last_sold_date: "2025-12-01",
  ...overrides,
});

const makeResponse = (overrides: Partial<AccountDetailsResponse> = {}): AccountDetailsResponse => ({
  account_name: "My Portfolio",
  holdings: [],
  closed_holdings: [],
  total_holding_count: 0,
  total_cost_basis: 0,
  total_realized_pnl: 0,
  total_unrealized_pnl: null,
  total_global_value: 0,
  total_dividends_received: 0,
  total_management_fees: 0,
  total_net_cash_input: 0,
  total_capital_brought_in: 0,
  outdated_price_count: 0,
  created_by: null,
  ...overrides,
});

describe("useAccountDetails — closed holdings (ACD-044–ACD-050)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // ACD-044 — closedHoldings array populated when response contains closed_holdings
  it("returns closedHoldings mapped from response.closed_holdings (ACD-044)", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({
        closed_holdings: [makeClosedHolding()],
      }),
    });
    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    expect(result.current.closedHoldings).toHaveLength(1);
    expect(result.current.closedHoldings.at(0)?.assetId).toBe("closed-1");
    expect(result.current.closedHoldings.at(0)?.assetName).toBe("Closed Corp");
  });

  // ACD-046 — closed holdings keep the core's order
  it("preserves closed_holdings order from backend response (ACD-046)", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({
        closed_holdings: [
          makeClosedHolding({ asset_id: "z", asset_name: "Zebra" }),
          makeClosedHolding({ asset_id: "a", asset_name: "Alpha" }),
        ],
      }),
    });
    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    expect(result.current.closedHoldings.at(0)?.assetName).toBe("Zebra");
    expect(result.current.closedHoldings.at(1)?.assetName).toBe("Alpha");
  });

  // ACD-050 — closedHoldings is empty array when response.closed_holdings is empty
  it("returns empty closedHoldings when response.closed_holdings is empty (ACD-050)", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({ closed_holdings: [] }),
    });
    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    expect(result.current.closedHoldings).toEqual([]);
  });

  // ACD-048 — summary.hasClosedHoldings is true when closed_holdings is non-empty
  it("summary hasClosedHoldings true when closed_holdings non-empty (ACD-048)", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({ closed_holdings: [makeClosedHolding()] }),
    });
    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    expect(result.current.summary?.hasClosedHoldings).toBe(true);
  });
});

// ---------------------------------------------------------------------------
// Market-price hook stubs (MKT-NNN)
// Assertion below is intentionally failing — implement useAccountDetails.ts to fix.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Cash tracking — CSH-019 / CSH-092 / CSH-095
// ---------------------------------------------------------------------------

const makeHolding = (overrides: Partial<HoldingDetail> = {}): HoldingDetail => ({
  asset_id: "asset-1",
  asset_name: "Apple",
  asset_reference: "AAPL",
  quantity: "2",
  average_price: 100_000_000,
  cost_basis: 200_000_000,
  realized_pnl: 0,
  asset_currency: "EUR",
  current_price: null,
  current_price_date: null,
  current_price_source: null,
  price_outdated: false,
  unrecorded_splits: [],
  marked_splits: [],
  realized_lost: 0,
  unrealized_pnl: null,
  performance_pct: null,
  dividends_received: 0,
  total_return_pct: null,
  fx_rate_date: null,
  management_fees: 0,
  market_value: 0,
  fee_rate_percent_micros: null,
  current_value: null,
  weight_pct: null,
  period_performance: {
    ytd: null,
    one_year: null,
    two_years: null,
    five_years: null,
    ten_years: null,
  },
  ...overrides,
});

const makeCashHolding = (overrides: Partial<HoldingDetail> = {}): HoldingDetail =>
  makeHolding({
    asset_id: "system-cash-eur",
    asset_name: "Cash EUR",
    asset_reference: "EUR",
    quantity: "500",
    average_price: 1_000_000,
    cost_basis: 500_000_000,
    realized_pnl: 0,
    ...overrides,
  });

describe("useAccountDetails — why a price was not updated (MKT-222)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState({ assets: [] });
  });

  it("attaches the reason the last fetch gave to its holding, in the live view", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({ holdings: [makeHolding()] }),
    });
    mockGetPriceFetchFailures.mockResolvedValueOnce({
      status: "ok",
      data: [{ asset_id: "asset-1", reason: "NoData", failed_at: "2026-10-18T08:00:00" }],
    });
    const { result } = renderHook(() => useAccountDetails("acc-1"));
    await act(async () => {});
    expect(result.current.holdings[0]?.fetchFailure).toEqual({
      key: "mkt.fetch_failure.NoData",
      failedOn: "2026-10-18",
    });
  });

  it("shows no reason when the read of the reasons fails", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({ holdings: [makeHolding()] }),
    });
    mockGetPriceFetchFailures.mockResolvedValueOnce({
      status: "error",
      error: { code: "DatabaseError" },
    });
    const live = renderHook(() => useAccountDetails("acc-1"));
    await act(async () => {});
    expect(live.result.current.holdings[0]?.fetchFailure).toBeNull();
    expect(live.result.current.error).toBeNull();
  });

  it("keeps the details when the read of the reasons throws", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({ holdings: [makeHolding()] }),
    });
    mockGetPriceFetchFailures.mockRejectedValueOnce(new Error("bridge down"));
    const { result } = renderHook(() => useAccountDetails("acc-1"));
    await act(async () => {});
    expect(result.current.holdings).toHaveLength(1);
    expect(result.current.error).toBeNull();
  });
});

describe("useAccountDetails — cash row (CSH-092 / CSH-095)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // CSH-092 — Cash row sorts to top of the active holdings list
  it("sorts cash row to the top of holdings (CSH-092)", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({
        holdings: [
          makeHolding({ asset_id: "z" }),
          makeCashHolding(),
          makeHolding({ asset_id: "a" }),
        ],
        total_holding_count: 3,
      }),
    });
    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    expect(result.current.holdings.at(0)?.isCash).toBe(true);
    expect(result.current.holdings.at(0)?.assetId).toBe("system-cash-eur");
  });

  // ACD-052 — the hook wires the account total into every row's weight %
  it("shows the backend's weight of each holding (ACD-052)", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({
        holdings: [makeHolding({ market_value: 220_000_000, weight_pct: 22_000_000 })],
        total_holding_count: 1,
        total_global_value: 1_000_000_000,
      }),
    });
    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    expect(result.current.holdings.at(0)?.weightPct).toBe("22,00%");
  });

  // CSH-090/095 — a 0-balance cash holding is surfaced in `holdings` (always-present cash row)
  it("surfaces a 0-balance cash holding in holdings (CSH-095)", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({
        holdings: [makeCashHolding({ quantity: "0" })],
        total_holding_count: 1,
      }),
    });
    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    const cash = result.current.holdings.find((h) => h.isCash);
    expect(cash).toBeDefined();
    expect(cash?.assetId).toBe("system-cash-eur");
  });
});

describe("useAccountDetails — market price events (MKT)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // MKT-036 — useAccountDetails re-fetches on AssetPriceUpdated event
  it("MKT-036 — re-fetches when AssetPriceUpdated event is received", async () => {
    // subscribeToEvents captures the callback so the test can fire it
    let capturedCallback: ((type: string) => void) | null = null;
    const mockSubscribe = vi.fn((cb: (type: string) => void) => {
      capturedCallback = cb;
      return Promise.resolve(() => {});
    });

    // Override the module-level mock for this test
    const { accountDetailsGateway } = await import("../gateway");
    (accountDetailsGateway.subscribeToEvents as ReturnType<typeof vi.fn>).mockImplementation(
      mockSubscribe,
    );

    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse(),
    });

    renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});

    const firstCallCount = mockGetAccountDetails.mock.calls.length;

    // Fire the AssetPriceUpdated event
    await act(async () => {
      capturedCallback?.("AssetPriceUpdated");
    });

    expect(mockGetAccountDetails.mock.calls.length).toBeGreaterThan(firstCallCount);
  });

  // ACC-021 — the header renders the account's name, so a rename re-fetches the view.
  it("re-fetches when AccountUpdated is received", async () => {
    let capturedCallback: ((type: string) => void) | null = null;
    const { accountDetailsGateway } = await import("../gateway");
    (accountDetailsGateway.subscribeToEvents as ReturnType<typeof vi.fn>).mockImplementation(
      vi.fn((cb: (type: string) => void) => {
        capturedCallback = cb;
        return Promise.resolve(() => {});
      }),
    );
    mockGetAccountDetails.mockResolvedValue({ status: "ok", data: makeResponse() });

    renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    const firstCallCount = mockGetAccountDetails.mock.calls.length;

    await act(async () => {
      capturedCallback?.("AccountUpdated");
    });

    expect(mockGetAccountDetails.mock.calls.length).toBeGreaterThan(firstCallCount);
  });

  // FXR-056 — a declared pair is announced; the valuation must follow.
  it("re-fetches on CurrencyPairUpdated (FXR-056)", async () => {
    let capturedCallback: ((type: string) => void) | null = null;
    const { accountDetailsGateway } = await import("../gateway");
    (accountDetailsGateway.subscribeToEvents as ReturnType<typeof vi.fn>).mockImplementation(
      vi.fn((cb: (type: string) => void) => {
        capturedCallback = cb;
        return Promise.resolve(() => {});
      }),
    );
    mockGetAccountDetails.mockResolvedValue({ status: "ok", data: makeResponse() });

    renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    const firstCallCount = mockGetAccountDetails.mock.calls.length;

    await act(async () => {
      capturedCallback?.("CurrencyPairUpdated");
    });
    expect(mockGetAccountDetails.mock.calls.length).toBeGreaterThan(firstCallCount);
  });

  // MKT-181 — per-asset price events are coalesced while a bulk fetch is active;
  // the view reloads once on AssetPriceFetchCompleted.
  it("MKT-181 — skips AssetPriceUpdated during an active fetch, reloads on completion", async () => {
    const { useAppStore } = await import("@/lib/store");
    let capturedCallback: ((type: string) => void) | null = null;
    const { accountDetailsGateway } = await import("../gateway");
    (accountDetailsGateway.subscribeToEvents as ReturnType<typeof vi.fn>).mockImplementation(
      vi.fn((cb: (type: string) => void) => {
        capturedCallback = cb;
        return Promise.resolve(() => {});
      }),
    );
    mockGetAccountDetails.mockResolvedValue({ status: "ok", data: makeResponse() });

    useAppStore.setState({ priceFetch: { active: true, done: 1, total: 3 } });
    renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    const initialCalls = mockGetAccountDetails.mock.calls.length;

    await act(async () => {
      capturedCallback?.("AssetPriceUpdated");
    });
    expect(mockGetAccountDetails.mock.calls.length).toBe(initialCalls);

    useAppStore.setState({ priceFetch: { active: false, done: 0, total: 0 } });
    await act(async () => {
      capturedCallback?.("AssetPriceFetchCompleted");
    });
    expect(mockGetAccountDetails.mock.calls.length).toBe(initialCalls + 1);
  });
});

// ---------------------------------------------------------------------------
// FXR-036 — re-fetch on CurrencyRateUpdated event
// ---------------------------------------------------------------------------

describe("useAccountDetails — CurrencyRateUpdated event (FXR-036)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("FXR-036 — re-fetches when CurrencyRateUpdated event is received", async () => {
    let capturedCallback: ((type: string) => void) | null = null;
    const mockSubscribe = vi.fn((cb: (type: string) => void) => {
      capturedCallback = cb;
      return Promise.resolve(() => {});
    });

    const { accountDetailsGateway } = await import("../gateway");
    (accountDetailsGateway.subscribeToEvents as ReturnType<typeof vi.fn>).mockImplementation(
      mockSubscribe,
    );

    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse(),
    });

    renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});

    const firstCallCount = mockGetAccountDetails.mock.calls.length;

    await act(async () => {
      capturedCallback?.("CurrencyRateUpdated");
    });

    expect(mockGetAccountDetails.mock.calls.length).toBeGreaterThan(firstCallCount);
  });
});

// ---------------------------------------------------------------------------
// FEE-064 — re-fetch on FeeScheduleUpdated event
// ---------------------------------------------------------------------------

describe("useAccountDetails — FeeScheduleUpdated event (FEE-064)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("FEE-064 — re-fetches when FeeScheduleUpdated event is received", async () => {
    let capturedCallback: ((type: string) => void) | null = null;
    const mockSubscribe = vi.fn((cb: (type: string) => void) => {
      capturedCallback = cb;
      return Promise.resolve(() => {});
    });

    const { accountDetailsGateway } = await import("../gateway");
    (accountDetailsGateway.subscribeToEvents as ReturnType<typeof vi.fn>).mockImplementation(
      mockSubscribe,
    );

    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse(),
    });

    renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});

    const firstCallCount = mockGetAccountDetails.mock.calls.length;

    await act(async () => {
      capturedCallback?.("FeeScheduleUpdated");
    });

    expect(mockGetAccountDetails.mock.calls.length).toBeGreaterThan(firstCallCount);
  });
});

describe("useAccountDetails — gateway throw fallback", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // Gateway throw path — getAccountDetails rejects → UNKNOWN_ERROR set, isLoading cleared
  it("falls back to UNKNOWN_ERROR and clears isLoading when gateway throws", async () => {
    mockGetAccountDetails.mockRejectedValue(new Error("boom"));

    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});

    expect(result.current.error).toEqual({ key: "error.Unknown" });
    expect(result.current.isLoading).toBe(false);
    expect(logger.error).toHaveBeenCalledWith("[useAccountDetails] fetch threw", {
      error: expect.any(Error),
    });
  });

  // Typed-error path — gateway returns status="error" → presenter maps the code to an i18n key
  it("maps typed AccountMutationError to inline i18n key and clears isLoading", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "error",
      error: { code: "AccountNotFound", account_id: "account-1" },
    });

    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});

    expect(result.current.error).toEqual({ key: "error.AccountNotFound" });
    expect(result.current.isLoading).toBe(false);
    expect(logger.error).toHaveBeenCalledWith("[useAccountDetails] fetch failed", {
      code: "AccountNotFound",
      account_id: "account-1",
    });
  });
});

// ---------------------------------------------------------------------------
// ACD-051 — holdings grouped by class: cash → Stocks → other, the core's order within each
// ---------------------------------------------------------------------------

describe("useAccountDetails — holdings display grouping (ACD-051)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState({
      assets: [
        { id: "stock-z", class: "Stocks" },
        { id: "stock-a", class: "Stocks" },
        { id: "crypto-1", class: "DigitalAsset" },
        { id: "bond-1", class: "Bonds" },
      ] as unknown as Asset[],
    });
  });

  afterEach(() => {
    useAppStore.setState({ assets: [] });
  });

  it("orders cash first, then Stocks, then other classes (ACD-051)", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({
        // The core's order (ACD-033): names compared as written, upper case first.
        holdings: [
          makeHolding({ asset_id: "crypto-1", asset_name: "Bitcoin" }),
          makeHolding({ asset_id: "stock-z", asset_name: "Zeta Corp" }),
          makeCashHolding(),
          makeHolding({ asset_id: "stock-a", asset_name: "alpha corp" }),
          makeHolding({ asset_id: "bond-1", asset_name: "acme bond" }),
        ],
        total_holding_count: 5,
      }),
    });
    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    expect(result.current.holdings.map((r) => r.assetId)).toEqual([
      "system-cash-eur", // cash group
      "stock-z", // Stocks group, the core's order kept
      "stock-a",
      "crypto-1", // other group, the core's order kept
      "bond-1",
    ]);
  });

  it("treats a holding whose asset is not in the catalog as 'other' (ACD-051)", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({
        holdings: [
          makeHolding({ asset_id: "unknown-1", asset_name: "Mystery" }),
          makeHolding({ asset_id: "stock-a", asset_name: "Alpha Corp" }),
        ],
        total_holding_count: 2,
      }),
    });
    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    expect(result.current.holdings.map((r) => r.assetId)).toEqual(["stock-a", "unknown-1"]);
  });
  // F29 — a change re-fetches the details without a loading state: the rows stay mounted.
  it("keeps the details on screen while a change re-fetches them", async () => {
    let capturedCallback: ((type: string) => void) | null = null;
    const { accountDetailsGateway } = await import("../gateway");
    (accountDetailsGateway.subscribeToEvents as ReturnType<typeof vi.fn>).mockImplementation(
      (cb: (type: string) => void) => {
        capturedCallback = cb;
        return Promise.resolve(() => {});
      },
    );
    mockGetAccountDetails.mockResolvedValue({ status: "ok", data: makeResponse() });
    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    expect(result.current.isLoading).toBe(false);
    mockGetAccountDetails.mockReturnValue(new Promise(() => {}));

    act(() => {
      capturedCallback?.("TransactionUpdated");
    });

    expect(result.current.isLoading).toBe(false);
  });
  // F29 — a retry the user asks for (the Retry button) shows the loading state.
  it("shows the loading state while the user retries", async () => {
    mockGetAccountDetails.mockResolvedValue({ status: "ok", data: makeResponse() });
    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    expect(result.current.isLoading).toBe(false);
    mockGetAccountDetails.mockReturnValue(new Promise(() => {}));

    act(() => {
      void result.current.reload();
    });

    expect(result.current.isLoading).toBe(true);
  });

  // F29 — switching accounts quickly never shows the one left behind: an answer for the
  // earlier account arriving last is dropped, and the loading state waits for the latest.
  it("drops an earlier account's answer that arrives last (F29)", async () => {
    let answerFirst: (value: unknown) => void = () => {};
    mockGetAccountDetails
      .mockImplementationOnce(() => new Promise((resolve) => (answerFirst = resolve)))
      .mockResolvedValueOnce({ status: "ok", data: makeResponse() });
    const { result, rerender } = renderHook(({ id }) => useAccountDetails(id), {
      initialProps: { id: "account-1" },
    });

    rerender({ id: "account-2" });
    await act(async () => {});
    await act(async () => {
      answerFirst({
        status: "ok",
        data: makeResponse({ closed_holdings: [makeClosedHolding()] }),
      });
    });

    expect(result.current.closedHoldings).toHaveLength(0);
    expect(result.current.isLoading).toBe(false);
  });
});

describe("useAccountDetails — the demo (DEM-017)", () => {
  afterEach(() => {
    useAppStore.setState({ demo: { available: false, open: false } });
  });

  // DEM-017-E1 (#1043) — the demo is dated 30 June 2026, whatever this computer's date: the
  // ages of its prices and rates are read at that date.
  it("reads the age of a price and of a rate at the demo's date", async () => {
    useAppStore.setState({ demo: { available: true, open: true, date: "2026-06-30" } });
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({
        holdings: [makeHolding({ current_price_date: "2026-06-30", fx_rate_date: "2026-06-28" })],
      }),
    });

    const { result } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});

    const row = result.current.holdings.at(0);
    expect(row?.staleness).toEqual({ key: "mkt.staleness_today" });
    expect(row?.fxStaleness).toEqual({
      key: "currency.rate_staleness_days_old",
      params: { days: 2 },
    });
  });

  // NUM-002 — a figure already shown follows a change of language at once.
  it("#1552 writes the figures shown in the new language at once", async () => {
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: makeResponse({
        holdings: [makeHolding({ current_value: 1_500_000_000 })],
        closed_holdings: [makeClosedHolding({ realized_pnl: 2_500_000_000 })],
        total_global_value: 3_500_000_000,
      }),
    });
    const { result, rerender } = renderHook(() => useAccountDetails("account-1"));
    await act(async () => {});
    const shown = () => [
      result.current.holdings[0]?.currentValue,
      result.current.closedHoldings[0]?.realizedPnl,
      result.current.summary?.totalGlobalValue,
    ];
    expect(shown()).toEqual(["1\u202f500,00", "2\u202f500,00", "3\u202f500,00"]);
    act(() => setDisplayLocale("de"));
    rerender();
    expect(shown()).toEqual(["1.500,00", "2.500,00", "3.500,00"]);
    act(() => setDisplayLocale("fr"));
  });
});
