import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  Account,
  AccountDetailsResponse,
  AccountPerformanceResponse,
  Asset,
  Event,
  HoldingDetail,
  PerformancePeriod,
} from "@/bindings";
import { setDisplayLocale } from "@/lib/displayLocale";
import { useAppStore } from "@/lib/store";
import { formatEndValue } from "../shared/presenter";

// Mock the gateway so no real Tauri calls fire (docs/test-rules.md § Mocking gateway modules)
vi.mock("../gateway");

const { mockShowSnackbar } = vi.hoisted(() => ({ mockShowSnackbar: vi.fn() }));

vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => mockShowSnackbar,
}));

// Identity i18n — t(key) === key so tests assert on stable keys (F24).
// t must be referentially stable across renders (like the real memoized t):
// it sits in effect dependency lists, and a fresh function per render would
// re-run those effects forever.
vi.mock("react-i18next", () => {
  const t = (key: string) => key;
  return {
    useTranslation: () => ({ t, i18n: { language: "en" } }),
  };
});

import * as gateway from "../gateway";
import { useGlobalPerformance } from "./useGlobalPerformance";

// ---- Fixtures ---------------------------------------------------------------

const makeYearRow = (overrides: Partial<PerformancePeriod> = {}): PerformancePeriod => ({
  year: 2025,
  month: null,
  end_value: 10_000_000_000,
  previous_value: 9_000_000_000,
  cash_flow: 500_000_000,
  asset_flow: 0,
  dividends: 120_000_000,
  pnl: 380_000_000,
  period_over_period: { gain: 500_000_000, pct: 5_000_000 },
  year_to_date: null,
  since_inception: { gain: 500_000_000, pct: 5_000_000 },
  since_inception_explained: false,
  at_cost: [],
  annualized_yield: { gain: 500_000_000, pct: 5_000_000 },
  ...overrides,
});

const makeResponse = (
  overrides: Partial<AccountPerformanceResponse> = {},
): AccountPerformanceResponse => ({
  account_name: "",
  currency: "EUR",
  lifetime_unavailable: null,
  yearly: [makeYearRow()],
  monthly: [],
  ...overrides,
});

const makeAccount = (overrides: Partial<Account> = {}): Account => ({
  id: "account-1",
  name: "Broker One",
  bank_name: "",
  currency: "EUR",
  management_fees_enabled: false,
  ...overrides,
});

const makeCatalogAsset = (overrides: Partial<Asset> = {}): Asset => ({
  id: "asset-1",
  name: "Apple Inc",
  reference: "AAPL",
  isin: null,
  class: "Stocks",
  currency: "USD",
  risk_level: 4,
  is_archived: false,
  price_refresh_blocked: false,
  interest_bearing: false,
  kind: "Custom",
  exchange: null,
  ...overrides,
});

const makeHolding = (overrides: Partial<HoldingDetail> = {}): HoldingDetail => ({
  asset_id: "asset-1",
  asset_name: "Apple Inc",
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

const makeDetailsResponse = (
  overrides: Partial<AccountDetailsResponse> = {},
): AccountDetailsResponse => ({
  account_name: "Broker One",
  holdings: [makeHolding({ asset_id: "system-cash-EUR", asset_name: "Cash" }), makeHolding()],
  closed_holdings: [],
  total_holding_count: 2,
  total_cost_basis: 200_000_000,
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

// ---- Tests ------------------------------------------------------------------

describe("useGlobalPerformance", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    useAppStore.setState({
      accounts: [
        makeAccount({ id: "account-2", name: "Zeta Bank" }),
        makeAccount({ id: "account-1", name: "Broker One" }),
      ],
      assets: [
        makeCatalogAsset({ id: "asset-2", name: "Microsoft Corp", reference: "MSFT" }),
        makeCatalogAsset(),
        makeCatalogAsset({ id: "asset-3", name: "Old Fund", is_archived: true }),
        makeCatalogAsset({ id: "system-cash-EUR", name: "Cash" }),
      ],
    });
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse(),
    });
    vi.mocked(gateway.globalPerformanceGateway.getAccountHoldings).mockResolvedValue({
      status: "ok",
      data: makeDetailsResponse(),
    });
    vi.mocked(gateway.globalPerformanceGateway.subscribeToEvents).mockResolvedValue(() => {});
  });

  // GPF-010 — default scope is the whole portfolio: (null, null)
  it("defaults to all accounts and all assets (GPF-010)", async () => {
    const { result } = renderHook(() => useGlobalPerformance());

    await waitFor(() => expect(result.current.isLoading).toBe(false));

    expect(result.current.selectedAccountId).toBeNull();
    expect(result.current.selectedAssetId).toBeNull();
    expect(result.current.scopeLabel).toBeNull();
    expect(gateway.globalPerformanceGateway.getGlobalPerformance).toHaveBeenCalledWith(null, null);
  });

  // GPF-011 — the reporting currency of the response is exposed
  it("exposes the response currency (GPF-011)", async () => {
    const { result } = renderHook(() => useGlobalPerformance());

    await waitFor(() => expect(result.current.currency).toBe("EUR"));
  });

  // The account selector offers every catalog account, name asc
  it("exposes the accounts catalog as account options, name asc", async () => {
    const { result } = renderHook(() => useGlobalPerformance());

    await waitFor(() =>
      expect(result.current.accountOptions).toEqual([
        { accountId: "account-1", accountName: "Broker One" },
        { accountId: "account-2", accountName: "Zeta Bank" },
      ]),
    );
  });

  // All-accounts scope — the asset selector offers the non-archived non-cash catalog, name asc
  it("offers the non-archived non-cash catalog assets when unscoped", async () => {
    const { result } = renderHook(() => useGlobalPerformance());

    await waitFor(() =>
      expect(result.current.assetOptions).toEqual([
        { assetId: "asset-1", assetName: "Apple Inc" },
        { assetId: "asset-2", assetName: "Microsoft Corp" },
      ]),
    );
  });

  // GPF-010 — selecting an account re-fetches with the account scope
  it("re-fetches with the account id when an account scope is selected (GPF-010)", async () => {
    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.setSelectedAccountId("account-1"));

    await waitFor(() =>
      expect(gateway.globalPerformanceGateway.getGlobalPerformance).toHaveBeenCalledWith(
        "account-1",
        null,
      ),
    );
    expect(result.current.selectedAccountId).toBe("account-1");
    await waitFor(() => expect(result.current.scopeLabel).toBe("Broker One"));
  });

  // Account scope — the asset selector switches to the account's non-cash holdings
  it("offers the scoped account's non-cash holdings as asset options", async () => {
    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.setSelectedAccountId("account-1"));

    await waitFor(() =>
      expect(result.current.assetOptions).toEqual([{ assetId: "asset-1", assetName: "Apple Inc" }]),
    );
    expect(gateway.globalPerformanceGateway.getAccountHoldings).toHaveBeenCalledWith("account-1");
  });

  // PRF-081 — the assets the scoped account sold are offered too, and named once chosen; all
  // accounts together have the catalog alone.
  it("offers the scoped account's closed positions", async () => {
    vi.mocked(gateway.globalPerformanceGateway.getAccountHoldings).mockResolvedValue({
      status: "ok",
      data: {
        ...makeDetailsResponse(),
        closed_holdings: [
          {
            asset_id: "ardent",
            asset_name: "Ardent",
            asset_reference: "ARDENT",
            realized_pnl: 0,
            dividends_received: 0,
            last_sold_date: "2016-06-01",
          },
        ],
      },
    });
    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.closedAssetOptions).toEqual([]);

    act(() => result.current.setSelectedAccountId("account-1"));
    await waitFor(() =>
      expect(result.current.closedAssetOptions).toEqual([
        { assetId: "ardent", assetName: "Ardent" },
      ]),
    );
    act(() => result.current.setSelectedAssetId("ardent"));

    await waitFor(() => expect(result.current.scopeLabel).toBe("Broker One — Ardent"));
  });

  // GPF-010 — selecting an asset re-fetches with both scope ids
  it("re-fetches with account and asset ids when both scopes are selected (GPF-010)", async () => {
    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.setSelectedAccountId("account-1"));
    await waitFor(() => expect(result.current.selectedAccountId).toBe("account-1"));

    act(() => result.current.setSelectedAssetId("asset-1"));

    await waitFor(() =>
      expect(gateway.globalPerformanceGateway.getGlobalPerformance).toHaveBeenCalledWith(
        "account-1",
        "asset-1",
      ),
    );
    await waitFor(() => expect(result.current.scopeLabel).toBe("Broker One — Apple Inc"));
  });

  // GPF-010 — an asset scope without an account scope reads the asset across accounts
  it("re-fetches with the asset id alone for the cross-account asset scope (GPF-010)", async () => {
    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.setSelectedAssetId("asset-2"));

    await waitFor(() =>
      expect(gateway.globalPerformanceGateway.getGlobalPerformance).toHaveBeenCalledWith(
        null,
        "asset-2",
      ),
    );
    await waitFor(() => expect(result.current.scopeLabel).toBe("Microsoft Corp"));
  });

  // Changing the account scope resets the asset scope to All assets
  it("resets the asset scope when the account scope changes", async () => {
    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.setSelectedAccountId("account-1"));
    await waitFor(() => expect(result.current.selectedAccountId).toBe("account-1"));
    act(() => result.current.setSelectedAssetId("asset-1"));
    await waitFor(() => expect(result.current.selectedAssetId).toBe("asset-1"));

    act(() => result.current.setSelectedAccountId("account-2"));

    expect(result.current.selectedAssetId).toBeNull();
    await waitFor(() =>
      expect(gateway.globalPerformanceGateway.getGlobalPerformance).toHaveBeenCalledWith(
        "account-2",
        null,
      ),
    );
    // The new account scope is never fetched with the previous asset scope.
    expect(gateway.globalPerformanceGateway.getGlobalPerformance).not.toHaveBeenCalledWith(
      "account-2",
      "asset-1",
    );
  });

  // Returning the account scope to All accounts re-fetches the whole portfolio
  it("re-fetches unscoped when the account scope returns to All accounts", async () => {
    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.setSelectedAccountId("account-1"));
    await waitFor(() => expect(result.current.selectedAccountId).toBe("account-1"));

    act(() => result.current.setSelectedAccountId(null));

    await waitFor(() => expect(result.current.selectedAccountId).toBeNull());
    const calls = vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mock.calls;
    expect(calls[calls.length - 1]).toEqual([null, null]);
  });

  // F27 — a gateway error surfaces as an i18n message with retry
  it("exposes the presented error and retries the fetch", async () => {
    localStorage.setItem("global_perf_view_mode", "year");
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });

    const { result } = renderHook(() => useGlobalPerformance());

    await waitFor(() =>
      expect(result.current.error).toEqual({
        key: "account_performance.error.database_error",
      }),
    );

    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse(),
    });
    await act(async () => result.current.retry());

    await waitFor(() => expect(result.current.error).toBeNull());
    expect(result.current.rows).toHaveLength(1);
  });

  // GPF-016 — opens in month view with the most recent year selected
  it("opens in month view with the most recent year by default (GPF-016)", async () => {
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({
        lifetime_unavailable: null,
        monthly: [makeYearRow({ year: 2025, month: 5 }), makeYearRow({ year: 2024, month: 12 })],
      }),
    });

    const { result } = renderHook(() => useGlobalPerformance());

    await waitFor(() => expect(result.current.viewMode).toBe("month"));
    expect(result.current.selectedYear).toBe(2025);
    expect(result.current.availableYears).toEqual([2025, 2024]);
  });

  // GPF-016 — a remembered "year" preference overrides the month-view default
  it("restores the remembered view mode over the default (GPF-016)", async () => {
    localStorage.setItem("global_perf_view_mode", "year");
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({
        lifetime_unavailable: null,
        monthly: [makeYearRow({ year: 2025, month: 5 })],
      }),
    });

    const { result } = renderHook(() => useGlobalPerformance());

    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.viewMode).toBe("year");
  });

  // GPF-016 — toggling the view mode persists the choice on the computer
  it("persists the view mode when the user toggles it (GPF-016)", async () => {
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({
        lifetime_unavailable: null,
        monthly: [makeYearRow({ year: 2025, month: 5 })],
      }),
    });

    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.viewMode).toBe("month"));

    act(() => result.current.setViewMode("year"));

    expect(result.current.viewMode).toBe("year");
    expect(localStorage.getItem("global_perf_view_mode")).toBe("year");
  });

  // GPF-015 — the empty portfolio read is exposed as isEmpty
  it("flags the empty portfolio (GPF-015)", async () => {
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({ yearly: [], monthly: [] }),
    });

    const { result } = renderHook(() => useGlobalPerformance());

    await waitFor(() => expect(result.current.isEmpty).toBe(true));
  });

  // F27 — a holdings-fetch failure surfaces via the snackbar, not just the log
  it("surfaces a holdings fetch failure via the snackbar (F27)", async () => {
    vi.mocked(gateway.globalPerformanceGateway.getAccountHoldings).mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });

    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.setSelectedAccountId("account-1"));

    await waitFor(() =>
      expect(mockShowSnackbar).toHaveBeenCalledWith(
        "account_performance.error.database_error",
        "error",
      ),
    );
  });

  // Stale-response guard — racing the two selectors never lets an older read win
  it("ignores a stale response when the account and asset scopes race", async () => {
    localStorage.setItem("global_perf_view_mode", "year");
    let resolveStale: (value: { status: "ok"; data: AccountPerformanceResponse }) => void =
      () => {};
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance)
      // Mount fetch (all accounts) — resolves normally.
      .mockResolvedValueOnce({ status: "ok", data: makeResponse() })
      // Account-scope fetch — held open, resolved last with old data.
      .mockReturnValueOnce(
        new Promise((resolve) => {
          resolveStale = resolve;
        }),
      )
      // Asset-scope fetch — resolves first with the fresh data.
      .mockResolvedValueOnce({
        status: "ok",
        data: makeResponse({ yearly: [makeYearRow({ year: 2025 })] }),
      });

    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.setSelectedAccountId("account-1"));
    act(() => result.current.setSelectedAssetId("asset-1"));
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.rows[0]?.year).toBe(2025);

    await act(async () => {
      resolveStale({
        status: "ok",
        data: makeResponse({ yearly: [makeYearRow({ year: 2020 })] }),
      });
    });

    // The newest response wins: the late account-scoped data is dropped.
    expect(result.current.rows[0]?.year).toBe(2025);
    expect(result.current.isLoading).toBe(false);
  });
  // DEM-017 (#1043) — the demo's year is the current one at the demo's date, whatever this
  // computer's.
  it("marks the demo's year as the current one", async () => {
    useAppStore.setState({ demo: { available: true, open: true, date: "2020-06-30" } });
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({ yearly: [makeYearRow({ year: 2020 })] }),
    });
    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    act(() => result.current.setViewMode("year"));
    expect(result.current.rows[0]?.isCurrentYear).toBe(true);
    useAppStore.setState({ demo: { available: false, open: false } });
  });
  // PRF-S8 (PRF-060) — an exchange rate recorded while the page is read refetches its figures.
  it("refetches when an exchange rate changes (PRF-S8)", async () => {
    let emit: ((type: Event["type"]) => void) | null = null;
    vi.mocked(gateway.globalPerformanceGateway.subscribeToEvents).mockImplementation((cb) => {
      emit = cb;
      return Promise.resolve(() => {});
    });
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({ yearly: [makeYearRow({ end_value: 900_000_000 })] }),
    });
    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    act(() => result.current.setViewMode("year"));
    expect(result.current.rows[0]?.endValueFormatted).toBe(formatEndValue(900_000_000));
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({ yearly: [makeYearRow({ end_value: 920_000_000 })] }),
    });

    act(() => emit?.("CurrencyRateUpdated"));

    await waitFor(() =>
      expect(result.current.rows[0]?.endValueFormatted).toBe(formatEndValue(920_000_000)),
    );
  });
  // PRF-060 — a refetch leaves the reader on the year they chose.
  it("keeps the chosen year when an exchange rate changes", async () => {
    let emit: ((type: Event["type"]) => void) | null = null;
    vi.mocked(gateway.globalPerformanceGateway.subscribeToEvents).mockImplementation((cb) => {
      emit = cb;
      return Promise.resolve(() => {});
    });
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({
        monthly: [makeYearRow({ year: 2026, month: 5 }), makeYearRow({ year: 2024, month: 12 })],
      }),
    });
    const { result } = renderHook(() => useGlobalPerformance());
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    act(() => result.current.setSelectedYear(2024));

    await act(async () => emit?.("CurrencyRateUpdated"));

    expect(gateway.globalPerformanceGateway.getGlobalPerformance).toHaveBeenCalledTimes(2);
    expect(result.current.selectedYear).toBe(2024);
  });
  // F29 — a change re-fetches the performance without a loading state.
  it("keeps the performance on screen while a change re-fetches it", async () => {
    let capturedCallback: ((type: Event["type"]) => void) | null = null;
    vi.mocked(gateway.globalPerformanceGateway.subscribeToEvents).mockImplementation((cb) => {
      capturedCallback = cb;
      return Promise.resolve(() => {});
    });
    const { result } = renderHook(() => useGlobalPerformance());
    await act(async () => {});
    expect(result.current.isLoading).toBe(false);
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockReturnValue(
      new Promise(() => {}),
    );

    act(() => {
      capturedCallback?.("TransactionUpdated");
    });

    expect(result.current.isLoading).toBe(false);
  });
  // F29 — a retry the user asks for (the Retry button) shows the loading state.
  it("shows the loading state while the user retries", async () => {
    const { result } = renderHook(() => useGlobalPerformance());
    await act(async () => {});
    expect(result.current.isLoading).toBe(false);
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockReturnValue(
      new Promise(() => {}),
    );

    act(() => {
      void result.current.retry();
    });

    expect(result.current.isLoading).toBe(true);
  });

  // NUM-002 — a figure already shown follows a change of language at once.
  it("#1552 writes the figures shown in the new language at once", async () => {
    vi.mocked(gateway.globalPerformanceGateway.getGlobalPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({ yearly: [makeYearRow({ end_value: 1_500_000_000 })] }),
    });
    const { result, rerender } = renderHook(() => useGlobalPerformance());
    await act(async () => {});
    act(() => result.current.setViewMode("year"));
    const shown = () => [
      result.current.rows[0]?.endValueFormatted,
      result.current.chartPoints.at(-1)?.valueFormatted,
    ];
    expect(shown()).toEqual(["1\u202f500,00", "1\u202f500,00"]);
    act(() => setDisplayLocale("de"));
    rerender();
    expect(shown()).toEqual(["1.500,00", "1.500,00"]);
    act(() => setDisplayLocale("fr"));
  });
});
