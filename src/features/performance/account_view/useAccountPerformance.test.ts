import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AccountDetailsResponse,
  AccountPerformanceResponse,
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
import { useAccountPerformance } from "./useAccountPerformance";

// ---- Fixtures ---------------------------------------------------------------

const BRIDGE_DEFAULTS = {
  previous_value: 9_000_000_000,
  cash_flow: 500_000_000,
  asset_flow: 0,
  dividends: 120_000_000,
  pnl: 380_000_000,
} satisfies Partial<PerformancePeriod>;

const makeYearRow = (overrides: Partial<PerformancePeriod> = {}): PerformancePeriod => ({
  year: 2025,
  month: null,
  end_value: 10_000_000_000,
  ...BRIDGE_DEFAULTS,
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
  account_name: "My Portfolio",
  currency: "EUR",
  lifetime_unavailable: null,
  yearly: [makeYearRow()],
  monthly: [],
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
  account_name: "My Portfolio",
  holdings: [
    makeHolding(),
    makeHolding({ asset_id: "asset-2", asset_name: "Microsoft Corp", asset_reference: "MSFT" }),
  ],
  closed_holdings: [],
  total_holding_count: 2,
  total_cost_basis: 400_000_000,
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

describe("useAccountPerformance — asset scope", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse(),
    });
    vi.mocked(gateway.accountPerformanceGateway.getAccountHoldings).mockResolvedValue({
      status: "ok",
      data: makeDetailsResponse(),
    });
    vi.mocked(gateway.accountPerformanceGateway.subscribeToEvents).mockResolvedValue(() => {});
  });

  // PRF-080 — default scope is the whole account (assetId null)
  it("defaults to the whole account and fetches with a null asset scope (PRF-080)", async () => {
    const { result } = renderHook(() => useAccountPerformance("account-1"));

    await waitFor(() => expect(result.current.isLoading).toBe(false));

    expect(result.current.selectedAssetId).toBeNull();
    expect(result.current.selectedAssetName).toBeNull();
    expect(gateway.accountPerformanceGateway.getAccountPerformance).toHaveBeenCalledWith(
      "account-1",
      null,
    );
  });

  // PRF-082 — the selector options come from the account's holdings
  it("exposes the account holdings as asset options (PRF-082)", async () => {
    const { result } = renderHook(() => useAccountPerformance("account-1"));

    await waitFor(() =>
      expect(result.current.assetOptions).toEqual([
        { assetId: "asset-1", assetName: "Apple Inc" },
        { assetId: "asset-2", assetName: "Microsoft Corp" },
      ]),
    );
  });

  // F34 — the asset picker by name, case ignored, whatever the core's order (ACD-033).
  it("offers the holdings by name", async () => {
    vi.mocked(gateway.accountPerformanceGateway.getAccountHoldings).mockResolvedValue({
      status: "ok",
      data: makeDetailsResponse({
        holdings: [
          makeHolding({ asset_id: "asset-z", asset_name: "Zebra" }),
          makeHolding({ asset_id: "asset-a", asset_name: "apple" }),
        ],
      }),
    });
    const { result } = renderHook(() => useAccountPerformance("account-1"));

    await waitFor(() =>
      expect(result.current.assetOptions.map((option) => option.assetId)).toEqual([
        "asset-a",
        "asset-z",
      ]),
    );
  });

  // PRF-015 — the year the user chose survives a re-fetch that still carries it, and
  // falls back to the most recent year when it does not.
  it("keeps the chosen year across a re-fetch (PRF-015)", async () => {
    let capturedCallback: ((type: Event["type"]) => void) | null = null;
    vi.mocked(gateway.accountPerformanceGateway.subscribeToEvents).mockImplementation((cb) => {
      capturedCallback = cb;
      return Promise.resolve(() => {});
    });
    const month = (year: number) => makeYearRow({ year, month: 1 });
    vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({ monthly: [month(2026), month(2021), month(2020)] }),
    });
    const { result } = renderHook(() => useAccountPerformance("account-1"));
    await waitFor(() => expect(result.current.selectedYear).toBe(2026));

    const fetched = () =>
      vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mock.calls.length;
    const before = fetched();
    act(() => result.current.setSelectedYear(2021));
    await act(async () => {
      capturedCallback?.("AssetPriceUpdated");
    });
    await waitFor(() => expect(fetched()).toBe(before + 1));
    expect(result.current.selectedYear).toBe(2021);

    vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({ monthly: [month(2026), month(2025)] }),
    });
    await act(async () => {
      capturedCallback?.("TransactionUpdated");
    });
    await waitFor(() => expect(result.current.selectedYear).toBe(2026));
  });

  // PRF-S1 / PRF-015 — the rows of an archived account end in 2019: the page opens there.
  it("opens on the latest year the rows hold, the current year or not (PRF-015)", async () => {
    vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({
        monthly: [makeYearRow({ year: 2019, month: 5 }), makeYearRow({ year: 2018, month: 12 })],
      }),
    });
    const { result } = renderHook(() => useAccountPerformance("account-1"));
    await waitFor(() => expect(result.current.selectedYear).toBe(2019));
    expect(result.current.availableYears).toEqual([2019, 2018]);
  });

  // PRF-015 — the chosen year belongs to its account: another account opens on its own
  // most recent year, even when it carries the year chosen on the first, and whatever
  // order the months arrive in.
  it("opens another account on its own most recent year (PRF-015)", async () => {
    const month = (year: number) => makeYearRow({ year, month: 1 });
    vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({ monthly: [month(2021), month(2026), month(2020)] }),
    });
    const { result, rerender } = renderHook(({ id }) => useAccountPerformance(id), {
      initialProps: { id: "account-1" },
    });
    await waitFor(() => expect(result.current.selectedYear).toBe(2026));
    act(() => result.current.setSelectedYear(2021));

    rerender({ id: "account-2" });

    await waitFor(() =>
      expect(
        vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance),
      ).toHaveBeenLastCalledWith("account-2", null),
    );
    await waitFor(() => expect(result.current.selectedYear).toBe(2026));
  });

  // PRF-080 — selecting an asset re-fetches with the scoped id
  it("re-fetches with the asset id when a scope is selected (PRF-080)", async () => {
    const { result } = renderHook(() => useAccountPerformance("account-1"));
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.setSelectedAssetId("asset-2"));

    await waitFor(() =>
      expect(gateway.accountPerformanceGateway.getAccountPerformance).toHaveBeenCalledWith(
        "account-1",
        "asset-2",
      ),
    );
    expect(result.current.selectedAssetId).toBe("asset-2");
    await waitFor(() => expect(result.current.selectedAssetName).toBe("Microsoft Corp"));
  });

  // PRF-080 — selecting "All assets" returns to the whole-account read
  it("re-fetches unscoped when the selection returns to All assets (PRF-080)", async () => {
    const { result } = renderHook(() => useAccountPerformance("account-1"));
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.setSelectedAssetId("asset-1"));
    await waitFor(() => expect(result.current.selectedAssetId).toBe("asset-1"));

    act(() => result.current.setSelectedAssetId(null));

    await waitFor(() => expect(result.current.selectedAssetId).toBeNull());
    const calls = vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mock.calls;
    expect(calls[calls.length - 1]).toEqual(["account-1", null]);
  });

  // PRF-080 — the scope is session- and account-local: a new account starts unscoped
  it("resets the scope to All assets when the account changes (PRF-080)", async () => {
    const { result, rerender } = renderHook(
      ({ accountId }: { accountId: string }) => useAccountPerformance(accountId),
      { initialProps: { accountId: "account-1" } },
    );
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    act(() => result.current.setSelectedAssetId("asset-1"));
    await waitFor(() => expect(result.current.selectedAssetId).toBe("asset-1"));

    rerender({ accountId: "account-2" });

    expect(result.current.selectedAssetId).toBeNull();
    await waitFor(() =>
      expect(gateway.accountPerformanceGateway.getAccountPerformance).toHaveBeenCalledWith(
        "account-2",
        null,
      ),
    );
    // The new account is never fetched with the previous account's scope.
    expect(gateway.accountPerformanceGateway.getAccountPerformance).not.toHaveBeenCalledWith(
      "account-2",
      "asset-1",
    );
  });

  // F27 — a holdings-fetch failure surfaces via the snackbar, not just the log
  it("surfaces a holdings fetch failure via the snackbar (F27)", async () => {
    vi.mocked(gateway.accountPerformanceGateway.getAccountHoldings).mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });

    renderHook(() => useAccountPerformance("account-1"));

    await waitFor(() =>
      expect(mockShowSnackbar).toHaveBeenCalledWith(
        "account_performance.error.database_error",
        "error",
      ),
    );
  });

  // Stale-response guard — an older in-flight read never overwrites a newer one
  it("ignores a stale response that resolves after a newer fetch", async () => {
    localStorage.setItem("perf_view_mode_account-1", "year");
    let resolveStale: (value: { status: "ok"; data: AccountPerformanceResponse }) => void =
      () => {};
    vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance)
      // Mount fetch (whole account) — held open, resolved last with old data.
      .mockReturnValueOnce(
        new Promise((resolve) => {
          resolveStale = resolve;
        }),
      )
      // Scoped fetch — resolves first with the fresh data.
      .mockResolvedValueOnce({
        status: "ok",
        data: makeResponse({ yearly: [makeYearRow({ year: 2025 })] }),
      });

    const { result } = renderHook(() => useAccountPerformance("account-1"));

    act(() => result.current.setSelectedAssetId("asset-2"));
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.rows[0]?.year).toBe(2025);

    await act(async () => {
      resolveStale({
        status: "ok",
        data: makeResponse({ yearly: [makeYearRow({ year: 2020 })] }),
      });
    });

    // The newest response wins: the late unscoped data is dropped.
    expect(result.current.rows[0]?.year).toBe(2025);
    expect(result.current.isLoading).toBe(false);
  });
  // DEM-017 (#1043) — the demo's year is the current one at the demo's date, whatever this
  // computer's.
  it("marks the demo's year as the current one", async () => {
    useAppStore.setState({ demo: { available: true, open: true, date: "2020-06-30" } });
    vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({ yearly: [makeYearRow({ year: 2020 })] }),
    });
    const { result } = renderHook(() => useAccountPerformance("account-1"));
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    act(() => result.current.setViewMode("year"));
    expect(result.current.rows[0]?.isCurrentYear).toBe(true);
    useAppStore.setState({ demo: { available: false, open: false } });
  });
  // PRF-S7 (PRF-060) — an exchange rate recorded while the page is read refetches its figures.
  it("refetches when an exchange rate changes (PRF-S7)", async () => {
    let emit: ((type: Event["type"]) => void) | null = null;
    vi.mocked(gateway.accountPerformanceGateway.subscribeToEvents).mockImplementation((cb) => {
      emit = cb;
      return Promise.resolve(() => {});
    });
    vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({ yearly: [makeYearRow({ end_value: 900_000_000 })] }),
    });
    const { result } = renderHook(() => useAccountPerformance("account-1"));
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    act(() => result.current.setViewMode("year"));
    expect(result.current.rows[0]?.endValueFormatted).toBe(formatEndValue(900_000_000));
    vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({ yearly: [makeYearRow({ end_value: 920_000_000 })] }),
    });

    act(() => emit?.("CurrencyRateUpdated"));

    await waitFor(() =>
      expect(result.current.rows[0]?.endValueFormatted).toBe(formatEndValue(920_000_000)),
    );
  });
  // F29 — a change re-fetches the performance without a loading state.
  it("keeps the performance on screen while a change re-fetches it", async () => {
    let capturedCallback: ((type: Event["type"]) => void) | null = null;
    vi.mocked(gateway.accountPerformanceGateway.subscribeToEvents).mockImplementation((cb) => {
      capturedCallback = cb;
      return Promise.resolve(() => {});
    });
    const { result } = renderHook(() => useAccountPerformance("account-1"));
    await act(async () => {});
    expect(result.current.isLoading).toBe(false);
    vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mockReturnValue(
      new Promise(() => {}),
    );

    act(() => {
      capturedCallback?.("TransactionUpdated");
    });

    expect(result.current.isLoading).toBe(false);
  });
  // F29 — a retry the user asks for (the Retry button) shows the loading state.
  it("shows the loading state while the user retries", async () => {
    const { result } = renderHook(() => useAccountPerformance("account-1"));
    await act(async () => {});
    expect(result.current.isLoading).toBe(false);
    vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mockReturnValue(
      new Promise(() => {}),
    );

    act(() => {
      void result.current.retry();
    });

    expect(result.current.isLoading).toBe(true);
  });

  // NUM-002 — a figure already shown follows a change of language at once.
  it("#1552 writes the figures shown in the new language at once", async () => {
    vi.mocked(gateway.accountPerformanceGateway.getAccountPerformance).mockResolvedValue({
      status: "ok",
      data: makeResponse({ yearly: [makeYearRow({ end_value: 1_500_000_000 })] }),
    });
    const { result, rerender } = renderHook(() => useAccountPerformance("account-1"));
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
